#!/usr/bin/env python3
"""Local music bridge for GTA VI - plays MP3s from a folder via MCI."""
import ctypes
import os
import re
import sys
import time
import random

# Only one bridge at a time: the mod checks for this named mutex before it starts one.
_mutex = ctypes.windll.kernel32.CreateMutexW(None, False, "Local\\GTA6LocalMusicBridge")
if ctypes.windll.kernel32.GetLastError() == 183:  # ERROR_ALREADY_EXISTS
    print("Local Music Bridge is already running.")
    sys.exit(0)

def find_game_dir():
    """The game folder is the parent of the `mods` folder this script sits in (directly, or in a
    subfolder such as mods\\local-music). Set LOCAL_MUSIC_GAME_DIR to override."""
    override = os.environ.get("LOCAL_MUSIC_GAME_DIR")
    if override:
        return override
    here = os.path.dirname(os.path.abspath(__file__))
    d = here
    while True:
        if os.path.basename(d).lower() == "mods":
            return os.path.dirname(d)
        parent = os.path.dirname(d)
        if parent == d:
            return here  # not inside a mods folder: treat the script's folder as the game folder
        d = parent

SUPPORTED_EXTS = (".mp3", ".wav", ".wma")

def dir_has_tracks(path):
    if not path or not os.path.isdir(path):
        return False
    try:
        for entry in os.listdir(path):
            if entry.lower().endswith(SUPPORTED_EXTS) and os.path.isfile(os.path.join(path, entry)):
                return True
    except OSError:
        pass
    return False

def parse_viper_game_dir(viper_home):
    if not viper_home:
        return None
    for fname in (".viper-update-state.toml", "config.toml", "settings.toml", "viper.toml"):
        p = os.path.join(viper_home, fname)
        if not os.path.isfile(p):
            continue
        try:
            with open(p, "r", encoding="utf-8", errors="replace") as f:
                text = f.read()
        except OSError:
            continue
        m = re.search(r'^\s*(?:game_exe|game_dir|game_path)\s*=\s*"([^"]+)"', text, re.MULTILINE | re.IGNORECASE)
        if not m:
            m = re.search(r"^\s*(?:game_exe|game_dir|game_path)\s*=\s*'([^']+)'", text, re.MULTILINE | re.IGNORECASE)
        if m:
            val = m.group(1).replace("\\\\", "\\").strip()
            if val.lower().endswith((".exe", ".viper", ".xex")):
                val = os.path.dirname(val)
            if val:
                return val
    return None

def discover_fallback_music_dir(mod_dir):
    """Multi-root fallback music folder discovery when config.txt has no music_dir yet."""
    override = os.environ.get("LOCAL_MUSIC_DIR", "").strip()
    if override:
        return override

    candidates = []
    seen = set()
    def add(p):
        if not p:
            return
        norm = os.path.normpath(p)
        key = norm.lower()
        if key not in seen:
            seen.add(key)
            candidates.append(norm)

    add(os.path.join(mod_dir, "music"))
    viper_home = os.environ.get("VIPER_HOME", "").strip()
    if not viper_home:
        local_app = os.environ.get("LOCALAPPDATA", "").strip()
        if local_app:
            viper_home = os.path.join(local_app, "VIper")
    game_dir = parse_viper_game_dir(viper_home)
    if game_dir:
        add(os.path.join(game_dir, "mods", "local-music", "music"))
    if viper_home:
        add(os.path.join(viper_home, "mods", "local-music", "music"))
    viper_mods = os.environ.get("VIPER_MODS_DIR", "").strip()
    if viper_mods:
        add(os.path.join(viper_mods, "local-music", "music"))
    try:
        add(os.path.join(os.getcwd(), "mods", "local-music", "music"))
    except OSError:
        pass

    for c in candidates:
        if dir_has_tracks(c):
            return c
    for c in candidates:
        if os.path.isdir(c):
            return c
    return candidates[0] if candidates else os.path.join(mod_dir, "music")

GAME_DIR = find_game_dir()
MOD_DIR = os.path.dirname(os.path.abspath(__file__))
if os.path.basename(MOD_DIR).lower() != "local-music":
    MOD_DIR = os.path.join(GAME_DIR, "mods", "local-music")
CMD_FILE = os.path.join(MOD_DIR, "cmd.txt")
STATE_FILE = os.path.join(MOD_DIR, "state.txt")
CONFIG_FILE = os.path.join(MOD_DIR, "config.txt")
MUSIC_DIR = discover_fallback_music_dir(MOD_DIR)
try:
    os.makedirs(MUSIC_DIR, exist_ok=True)
except OSError:
    pass

# MCI via ctypes
winmm = ctypes.windll.winmm

def mci(cmd):
    buf = ctypes.create_unicode_buffer(256)
    r = winmm.mciSendStringW(cmd, buf, 256, 0)
    return r, buf.value

# Scan music folder (safe with brackets/special chars in paths; case-insensitive)
def scan_tracks():
    if not MUSIC_DIR or not os.path.isdir(MUSIC_DIR):
        return []
    found = []
    try:
        for entry in sorted(os.listdir(MUSIC_DIR), key=lambda s: s.lower()):
            if entry.lower().endswith(SUPPORTED_EXTS):
                full = os.path.join(MUSIC_DIR, entry)
                if os.path.isfile(full):
                    found.append(full)
    except OSError:
        pass
    return found

tracks = scan_tracks()
current = 0
playing = False
loaded = False

# Shuffle: written by the mod to config.txt ("shuffle=1"/"shuffle=0"); re-read when it changes.
# Shuffled playback walks a random permutation of the tracks (no repeats until all have played).
shuffle = True
order = []   # play order (track indices)
pos = 0      # position of `current` inside `order`
_cfg_mtime = None

def build_order():
    """Rebuilds the play order so that `current` stays where it is in it."""
    global order, pos
    n = len(tracks)
    if n == 0:
        order, pos = [], 0
        return
    if shuffle:
        rest = [i for i in range(n) if i != current]
        random.shuffle(rest)
        order = [current] + rest
        pos = 0
    else:
        order = list(range(n))
        pos = current if current < n else 0

def load_config():
    """Applies config.txt when it has changed since the last look."""
    global shuffle, _cfg_mtime, MUSIC_DIR, tracks, current
    try:
        m = os.path.getmtime(CONFIG_FILE)
    except OSError:
        return
    if m == _cfg_mtime:
        return
    _cfg_mtime = m
    new_music_dir = None
    try:
        with open(CONFIG_FILE, "r", encoding="utf-8") as f:
            for line in f.read().splitlines():
                stripped = line.strip()
                lower = stripped.lower()
                if lower.startswith("shuffle="):
                    new = stripped.split("=", 1)[1].strip().lower() in ("1", "true", "yes", "on")
                    if new != shuffle:
                        shuffle = new
                        build_order()
                        print("Shuffle %s" % ("on" if shuffle else "off"))
                elif lower.startswith("music_dir="):
                    val = stripped.split("=", 1)[1].strip()
                    if val:
                        new_music_dir = os.path.normpath(val)
    except OSError:
        pass

    if new_music_dir and new_music_dir.lower() != os.path.normpath(MUSIC_DIR).lower():
        MUSIC_DIR = new_music_dir
        try:
            os.makedirs(MUSIC_DIR, exist_ok=True)
        except OSError:
            pass
        tracks = scan_tracks()
        current = random.randrange(len(tracks)) if (shuffle and tracks) else 0
        build_order()
        print("Music folder set to: %s (%d tracks)" % (MUSIC_DIR, len(tracks)))

def get_track_name(path):
    return os.path.splitext(os.path.basename(path))[0]

def write_state():
    name = get_track_name(tracks[current]) if tracks and current < len(tracks) else ""
    state = "seq=1\nconnected=true\nplaying=%s\ntrack=%s\nartist=Local Music\nalbum=\ndevice=PC\nvolume=100\nerror=\n" % ("true" if playing else "false", name)
    os.makedirs(MOD_DIR, exist_ok=True)
    with open(STATE_FILE, "w", encoding="utf-8") as f:
        f.write(state)

def play_track(idx):
    global current, playing, loaded, pos
    if not tracks or idx >= len(tracks):
        return
    mci("close music")
    r, _ = mci('open "%s" type mpegvideo alias music' % tracks[idx])
    if r == 0:
        mci("play music")
        current = idx
        if idx in order:
            pos = order.index(idx)
        playing = True
        loaded = True
        print("Now Playing: %s" % get_track_name(tracks[idx]))
    else:
        print("Failed to open track (err %d): %s" % (r, tracks[idx]))
    write_state()

def pause_music():
    global playing
    mci("pause music")
    playing = False
    write_state()

def resume_music():
    global playing
    r, _ = mci("resume music")
    if r != 0:
        play_track(current)
    else:
        playing = True
    write_state()

def stop_music():
    global playing, loaded
    mci("stop music")
    mci("close music")
    playing = False
    loaded = False
    write_state()

def next_track():
    global pos
    if not tracks:
        return
    if len(order) != len(tracks):
        build_order()
    pos += 1
    if pos >= len(order):
        if shuffle:
            # New round: reshuffle, but don't start it with the track that just played.
            last = order[-1]
            rest = list(range(len(tracks)))
            random.shuffle(rest)
            if len(rest) > 1 and rest[0] == last:
                rest[0], rest[1] = rest[1], rest[0]
            order[:] = rest
        pos = 0
    play_track(order[pos])

def prev_track():
    global pos
    if not tracks:
        return
    if len(order) != len(tracks):
        build_order()
    pos = (pos - 1) % len(order)
    play_track(order[pos])

def track_finished():
    """True when the current track has played to its end (so the next one should start)."""
    if not playing or not loaded:
        return False
    r, mode = mci("status music mode")
    return r == 0 and mode == "stopped"

# --- Exit with the game ------------------------------------------------------
# The mod writes the game's process id to game.pid when it starts. When that process ends the
# bridge pauses, releases the audio and exits (so it never keeps playing after the game closes).
PID_FILE = os.path.join(MOD_DIR, "game.pid")
_k32 = ctypes.windll.kernel32
_k32.OpenProcess.restype = ctypes.c_void_p
_k32.OpenProcess.argtypes = [ctypes.c_uint32, ctypes.c_int, ctypes.c_uint32]
_k32.WaitForSingleObject.argtypes = [ctypes.c_void_p, ctypes.c_uint32]
_k32.CloseHandle.argtypes = [ctypes.c_void_p]
_watch_pid = 0       # pid currently being watched
_watch_seen = False  # whether that pid was ever seen running (a stale pid from an old run is ignored)

def game_exited():
    global _watch_pid, _watch_seen
    try:
        with open(PID_FILE, "r", encoding="utf-8") as f:
            pid = int(f.read().strip() or 0)
    except (OSError, ValueError):
        return False
    if pid <= 0:
        return False
    if pid != _watch_pid:
        _watch_pid, _watch_seen = pid, False
    h = _k32.OpenProcess(0x00100000 | 0x1000, 0, pid)  # SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION
    if not h:
        # ERROR_INVALID_PARAMETER (87): no such process any more.
        return _watch_seen and _k32.GetLastError() == 87
    try:
        alive = _k32.WaitForSingleObject(h, 0) == 0x102  # WAIT_TIMEOUT: still running
    finally:
        _k32.CloseHandle(h)
    if alive:
        _watch_seen = True
        return False
    return _watch_seen

def shutdown(reason):
    print("Exiting (%s)." % reason)
    try:
        stop_music()
    except Exception:
        pass
    sys.exit(0)

# Main loop
load_config()
if not tracks:
    tracks = scan_tracks()
print("Local Music Bridge started. Music dir: %s (%d tracks)." % (MUSIC_DIR, len(tracks)))
if shuffle and tracks:
    current = random.randrange(len(tracks))
build_order()
write_state()

last_cmd_seq = 0
while True:
    try:
        if os.path.exists(CMD_FILE):
            with open(CMD_FILE, "r", encoding="utf-8") as f:
                lines = f.read().strip().split("\n")
            cmd_seq = 0
            cmd = ""
            for line in lines:
                line = line.strip()
                if line.startswith("seq="):
                    try:
                        cmd_seq = int(line[4:])
                    except ValueError:
                        pass
                elif line.startswith("cmd="):
                    cmd = line[4:].strip()

            if cmd_seq > last_cmd_seq and cmd:
                last_cmd_seq = cmd_seq
                print("Command: %s" % cmd)
                if cmd == "play":
                    if not tracks:
                        tracks = scan_tracks()
                        if tracks:
                            current = random.randrange(len(tracks)) if shuffle else 0
                            build_order()
                    if not playing:
                        if loaded:
                            resume_music()
                        else:
                            play_track(current)
                elif cmd == "pause":
                    if playing:
                        pause_music()
                elif cmd == "toggle":
                    if playing:
                        pause_music()
                    else:
                        if loaded:
                            resume_music()
                        else:
                            play_track(current)
                elif cmd == "next":
                    next_track()
                elif cmd == "prev":
                    prev_track()
                elif cmd == "stop":
                    stop_music()
                elif cmd == "sync":
                    write_state()
                elif cmd == "quit":
                    shutdown("quit command")
                elif cmd.startswith("vol "):
                    try:
                        vol = int(cmd[4:])
                        mci("setaudio music volume to %d" % (vol * 10))
                    except ValueError:
                        pass
                # Clear cmd file
                try:
                    os.remove(CMD_FILE)
                except OSError:
                    pass
    except Exception as e:
        print("Error: %s" % e)

    try:
        load_config()
        if track_finished():
            next_track()
    except Exception as e:
        print("Error: %s" % e)

    if game_exited():
        shutdown("the game closed")
    time.sleep(0.2)
