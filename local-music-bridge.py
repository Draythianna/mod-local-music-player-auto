#!/usr/bin/env python3
"""Local music bridge for GTA VI - plays MP3s from a folder via MCI."""
import ctypes
import os
import sys
import time
import glob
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

GAME_DIR = find_game_dir()
MOD_DIR = os.path.join(GAME_DIR, "mods", "local-music")
MUSIC_DIR = os.path.join(MOD_DIR, "music")
os.makedirs(MUSIC_DIR, exist_ok=True)
CMD_FILE = os.path.join(MOD_DIR, "cmd.txt")
STATE_FILE = os.path.join(MOD_DIR, "state.txt")
CONFIG_FILE = os.path.join(MOD_DIR, "config.txt")

# MCI via ctypes
winmm = ctypes.windll.winmm

def mci(cmd):
    buf = ctypes.create_unicode_buffer(256)
    r = winmm.mciSendStringW(cmd, buf, 256, 0)
    return r, buf.value

# Scan music folder
def scan_tracks():
    tracks = sorted(glob.glob(os.path.join(MUSIC_DIR, "*.mp3")))
    return tracks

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
    global shuffle, _cfg_mtime
    try:
        m = os.path.getmtime(CONFIG_FILE)
    except OSError:
        return
    if m == _cfg_mtime:
        return
    _cfg_mtime = m
    try:
        with open(CONFIG_FILE, "r", encoding="utf-8") as f:
            for line in f.read().splitlines():
                if line.strip().lower().startswith("shuffle="):
                    new = line.split("=", 1)[1].strip().lower() in ("1", "true", "yes", "on")
                    if new != shuffle:
                        shuffle = new
                        build_order()
                        print("Shuffle %s" % ("on" if shuffle else "off"))
    except OSError:
        pass

def get_track_name(path):
    return os.path.basename(path).replace(".mp3", "")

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
print("Local Music Bridge started. Found %d tracks." % len(tracks))
load_config()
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
