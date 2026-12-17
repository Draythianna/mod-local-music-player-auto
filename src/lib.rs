//! Local Music: plays your own MP3s through GTA VI's in-game car radio wheel.
//!
//! Music only plays while the radio wheel is on the selected "station":
//!
//! * `mode = "station"` (default): music plays while you are in a vehicle and the wheel is tuned to
//!   the station you bound with `Ctrl+Up` ("bind current station"). Pick any station you never
//!   listen to, tune to it, press `Ctrl+Up` once, and that slot becomes your local music slot.
//! * `mode = "off"`: music plays while you are in a vehicle and the wheel is set to **Radio OFF**.
//!
//! Leaving the vehicle or tuning to any other station pauses the music, and the play / next /
//! previous controls are ignored until the radio is selected again. The radio-wheel detection is
//! ported from the Spotify Radio mod.
//!
//! `Ctrl+Down` toggles an **override** that plays the music anywhere the radio isn't already
//! playing a game station (on foot, or in a vehicle with the wheel on OFF or your music slot).
//! Tuning to a real game station cancels the override, so the two never overlap.

#![cfg_attr(not(test), no_std)]

extern crate alloc;

mod paths;

use alloc::format;
use alloc::rc::Rc;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::cell::RefCell;
use core::ffi::c_void;

use viper::audio::{self, RadioStation};
use viper::controls::{self, Control};
use viper::host;
use viper::{Chord, Flow, Game, GameEvent, Key, Mod};

#[cfg(not(test))]
viper::register!(register);

const CMD_FILE: &str = "cmd.txt";
const STATE_FILE: &str = "state.txt";

const POLL_MS: u64 = 200;
const RADIO_POLL_MS: u64 = 350;

// Game control for controller button (INPUT_CONTEXT = usually a face button)
const CTRL_PLAY_PAUSE: Control = Control::named("INPUT_CONTEXT");

/// Which radio-wheel selection lets the music play.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RadioMode {
    /// Wheel set to Radio OFF.
    RadioOff,
    /// Wheel tuned to the bound station hash.
    Station,
}

impl RadioMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::RadioOff => "off",
            Self::Station => "station",
        }
    }

    fn parse(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" | "radio_off" | "radiooff" => Some(Self::RadioOff),
            "station" | "dedicated" | "dedicated_station" => Some(Self::Station),
            _ => None,
        }
    }
}

/// `(in a vehicle, the station the player is tuned to)`, or `None` before the player exists.
fn wheel_state(g: &Game<'_>) -> Option<(bool, Option<RadioStation>)> {
    let me = g.player().ok()?;
    let in_vehicle = me.vehicle().ok().flatten().is_some();
    Some((in_vehicle, audio::player_radio_station(g)))
}

// ---------------------------------------------------------------------------------------------
// Embedded bridge: extracted into the mod's folder and launched when the mod starts.
// ---------------------------------------------------------------------------------------------

const BRIDGE_BAT: &[u8] = include_bytes!("../run_bridge.bat");
const BRIDGE_PY: &[u8] = include_bytes!("../local-music-bridge.py");
const README_MD: &[u8] = include_bytes!("../README.md");

/// Files written into `mods\local-music\` at start (only when missing or different).
const EMBEDDED: [(&str, &[u8]); 3] = [
    ("run_bridge.bat", BRIDGE_BAT),
    ("local-music-bridge.py", BRIDGE_PY),
    ("README-local-music.md", README_MD),
];

/// Named mutex the bridge holds while it runs (see `local-music-bridge.py`).
const BRIDGE_MUTEX: &str = "Local\\GTA6LocalMusicBridge";

const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const SYNCHRONIZE: u32 = 0x0010_0000;

type Handle = *mut c_void;

#[repr(C)]
struct StartupInfoW {
    cb: u32,
    reserved: *mut u16,
    desktop: *mut u16,
    title: *mut u16,
    x: u32,
    y: u32,
    x_size: u32,
    y_size: u32,
    x_count_chars: u32,
    y_count_chars: u32,
    fill_attribute: u32,
    flags: u32,
    show_window: u16,
    cb_reserved2: u16,
    reserved2: *mut u8,
    std_input: Handle,
    std_output: Handle,
    std_error: Handle,
}

#[repr(C)]
struct ProcessInformation {
    process: Handle,
    thread: Handle,
    process_id: u32,
    thread_id: u32,
}

type OpenMutexWFn = unsafe extern "system" fn(u32, i32, *const u16) -> Handle;
type GetCurrentProcessIdFn = unsafe extern "system" fn() -> u32;
type CloseHandleFn = unsafe extern "system" fn(Handle) -> i32;
type CreateProcessWFn = unsafe extern "system" fn(
    *const u16,
    *mut u16,
    *const c_void,
    *const c_void,
    i32,
    u32,
    *const c_void,
    *const u16,
    *const StartupInfoW,
    *mut ProcessInformation,
) -> i32;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(core::iter::once(0)).collect()
}

/// Resolves a kernel32 export from the host process (VIper mods have no import table).
unsafe fn kernel32<T: Copy>(name: &str) -> Option<T> {
    let p = host::resolve_proc("kernel32.dll", name)
        .or_else(|| host::resolve_proc("kernelbase.dll", name))?;
    Some(core::mem::transmute_copy::<*const c_void, T>(&p))
}

/// Writes the embedded bridge files into the mod's folder when they are missing or out of date.
fn install_bridge_files(g: &Game<'_>) {
    for (name, data) in EMBEDDED {
        let up_to_date = g.read_mod_file(name).map(|d| d.as_slice() == data).unwrap_or(false);
        if !up_to_date {
            match g.write_mod_file(name, data) {
                Ok(()) => viper::log!("local-music: wrote {}", name),
                Err(_) => viper::log!("local-music: could not write {}", name),
            }
        }
    }
}

/// Whether a bridge already holds the named mutex (`None` if that can't be told).
fn bridge_running() -> Option<bool> {
    unsafe {
        let open: OpenMutexWFn = kernel32("OpenMutexW")?;
        let close: CloseHandleFn = kernel32("CloseHandle")?;
        let name = wide(BRIDGE_MUTEX);
        let h = open(SYNCHRONIZE, 0, name.as_ptr());
        if h.is_null() {
            Some(false)
        } else {
            close(h);
            Some(true)
        }
    }
}

/// Starts `run_bridge.bat`, in its own console window or (`hide`) with no window at all. Returns whether the process was created.
#[cfg(not(test))]
fn start_bridge(hide: bool, expected_pid: Option<u32>) -> bool {
    let (mod_dir, searched) = paths::resolve_mod_dir_for_bridge(expected_pid);
    let Some(dir) = mod_dir else {
        viper::log!(
            "local-music: could not locate run_bridge.bat (searched: {})",
            searched.join(" | ")
        );
        return false;
    };
    let bat = paths::join_path(&dir, "run_bridge.bat");
    let mut cmdline = wide(&format!(
        "cmd.exe /c \"\"{}\"{}\"",
        bat,
        if hide { " hidden" } else { "" }
    ));
    let cwd = wide(&dir);
    unsafe {
        let Some(create) = kernel32::<CreateProcessWFn>("CreateProcessW") else {
            viper::log!("local-music: CreateProcessW not found");
            return false;
        };
        let close: Option<CloseHandleFn> = kernel32("CloseHandle");
        let si: StartupInfoW = core::mem::zeroed();
        let si = StartupInfoW { cb: core::mem::size_of::<StartupInfoW>() as u32, ..si };
        let mut pi: ProcessInformation = core::mem::zeroed();
        let ok = create(
            core::ptr::null(),
            cmdline.as_mut_ptr(),
            core::ptr::null(),
            core::ptr::null(),
            0,
            if hide { CREATE_NO_WINDOW } else { CREATE_NEW_CONSOLE },
            core::ptr::null(),
            cwd.as_ptr(),
            &si,
            &mut pi,
        );
        if ok == 0 {
            viper::log!("local-music: could not start {}", bat);
            return false;
        }
        if let Some(close) = close {
            close(pi.process);
            close(pi.thread);
        }
    }
    viper::log!("local-music: started the bridge from {}", dir);
    true
}

#[cfg(test)]
fn start_bridge(_hide: bool, _expected_pid: Option<u32>) -> bool {
    false
}

/// Extracts the embedded files and, unless a bridge is already running, starts one.
fn ensure_bridge(g: &Game<'_>, launch: bool, hide: bool, shuffle: bool, music_folder: &str) {
    install_bridge_files(g);
    let pid = write_game_pid(g);
    #[cfg(not(test))]
    let resolved_music = {
        let res = paths::resolve_music_dir(music_folder);
        viper::log!(
            "local-music: music dir = {} ({}); searched: {}",
            res.path,
            res.reason,
            res.searched.join(" | ")
        );
        res.path
    };
    #[cfg(test)]
    let resolved_music = music_folder.to_string();

    // The bridge reads this (and re-reads it when it changes).
    let cfg_body = format!(
        "shuffle={}\nmusic_dir={}\n",
        if shuffle { 1 } else { 0 },
        resolved_music
    );
    let _ = g.write_mod_file("config.txt", cfg_body.as_bytes());
    if !launch {
        return;
    }
    match bridge_running() {
        Some(true) => viper::log!("local-music: bridge already running"),
        Some(false) => {
            let _ = start_bridge(hide, pid);
        }
        None => viper::log!("local-music: could not check for a running bridge; not starting one"),
    }
}

/// Tells the bridge which process to watch so it can exit when the game does.
fn write_game_pid(g: &Game<'_>) -> Option<u32> {
    let pid = unsafe { kernel32::<GetCurrentProcessIdFn>("GetCurrentProcessId").map(|f| f()) };
    match pid {
        Some(pid) if pid != 0 => {
            let _ = g.write_mod_file("game.pid", format!("{}\n", pid).as_bytes());
            Some(pid)
        }
        _ => {
            viper::log!("local-music: could not read the game's process id; the bridge will not exit with the game");
            None
        }
    }
}

static mut CMD_SEQ: u64 = 0;

fn send_cmd(g: &Game<'_>, cmd: &str) {
    unsafe {
        CMD_SEQ = CMD_SEQ.wrapping_add(1).max(1);
        let body = format!("seq={}\ncmd={}\n", CMD_SEQ, cmd);
        let _ = g.write_mod_file(CMD_FILE, body.as_bytes());
        viper::log!("local-music: sent cmd #{}: {}", CMD_SEQ, cmd);
    }
}

fn read_state(g: &Game<'_>) -> (String, bool) {
    let Ok(text) = g.read_mod_text(STATE_FILE) else {
        return (String::new(), false);
    };
    let mut track = String::new();
    let mut playing = false;
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some((k, v)) = line.split_once('=') {
            match k.trim() {
                "track" => track = v.trim().to_string(),
                "playing" => playing = matches!(v.trim(), "1" | "true" | "yes"),
                _ => {}
            }
        }
    }
    (track, playing)
}

struct Shared {
    last_track: String,
    // Controller state tracking
    ctrl_was_pressed: bool,

    // Radio wheel gate
    mode: RadioMode,
    /// Station hash used when `mode == RadioMode::Station` (0 = not bound yet).
    station_hash: u32,
    /// True while the player is in a vehicle with the wheel on the selected slot.
    engaged: bool,
    in_vehicle: bool,
    unbound_warned: bool,
    /// Extract and launch the embedded bridge when the mod starts.
    launch_bridge: bool,
    /// Start the bridge with no console window.
    hide_terminal: bool,
    /// Show a "Now Playing" toast when the track changes.
    show_now_playing: bool,
    /// Play tracks in random order.
    shuffle: bool,
    /// Show help hints ("tune to your station first" and similar).
    show_hints: bool,
    /// React to the game's INPUT_CONTEXT control as a play/pause button. On keyboard and mouse that
    /// control can be a key such as the right arrow, so it can be switched off.
    controller_play_pause: bool,
    /// Manual override: play outside the radio wheel unless a game station is playing.
    override_on: bool,
    /// Optional custom music folder (absolute path or relative subpath; empty = auto multi-root).
    music_folder: String,
}

impl Shared {
    fn new() -> Self {
        Self {
            last_track: String::new(),
            ctrl_was_pressed: false,
            mode: RadioMode::Station,
            station_hash: 0,
            engaged: false,
            in_vehicle: false,
            unbound_warned: false,
            launch_bridge: true,
            hide_terminal: true,
            show_now_playing: true,
            shuffle: true,
            show_hints: true,
            controller_play_pause: false,
            override_on: false,
            music_folder: String::new(),
        }
    }

    fn load_settings(&mut self, g: &Game<'_>) {
        let s = g.settings();
        if let Some(m) = s.get("mode").as_deref().and_then(RadioMode::parse) {
            self.mode = m;
        }
        if let Some(h) = s.get_u64("station_hash") {
            self.station_hash = h as u32;
        }
        if let Some(b) = s.get_bool("launch_bridge") {
            self.launch_bridge = b;
        }
        if let Some(b) = s.get_bool("hide_terminal") {
            self.hide_terminal = b;
        }
        if let Some(b) = s.get_bool("show_now_playing") {
            self.show_now_playing = b;
        }
        if let Some(b) = s.get_bool("shuffle") {
            self.shuffle = b;
        }
        if let Some(b) = s.get_bool("show_hints") {
            self.show_hints = b;
        }
        if let Some(b) = s.get_bool("controller_play_pause") {
            self.controller_play_pause = b;
        }
        if let Some(dir) = s.get("music_folder") {
            self.music_folder = dir.trim().to_string();
        }
    }

    fn save_settings(&self, g: &Game<'_>) {
        let s = g.settings();
        let _ = s.set("mode", self.mode.as_str());
        let _ = s.set("station_hash", &format!("0x{:08X}", self.station_hash));
        let _ = s.save();
    }

    /// Whether the music should currently be allowed to play.
    fn is_engaged(&self, in_vehicle: bool, station: Option<RadioStation>) -> bool {
        if !in_vehicle {
            return false;
        }
        match self.mode {
            RadioMode::RadioOff => {
                station.is_none() || station == Some(RadioStation::named("OFF"))
            }
            RadioMode::Station => {
                self.station_hash != 0 && station == Some(RadioStation(self.station_hash))
            }
        }
    }

    /// True when a real game station is playing, i.e. one that is neither Radio OFF nor your
    /// music slot. The override must never run on top of it.
    fn station_blocks(&self, in_vehicle: bool, station: Option<RadioStation>) -> bool {
        if !in_vehicle {
            return false;
        }
        let Some(st) = station else { return false };
        if st == RadioStation::named("OFF") {
            return false;
        }
        let is_music_slot =
            self.mode == RadioMode::Station && self.station_hash != 0 && st.hash() == self.station_hash;
        !is_music_slot
    }

    /// Re-evaluates the radio wheel and plays / pauses on transitions.
    fn poll_radio(&mut self, g: &Game<'_>) {
        let Some((in_vehicle, station)) = wheel_state(g) else { return };

        // A real game station always wins over the override.
        if self.override_on && self.station_blocks(in_vehicle, station) {
            self.override_on = false;
            let _ = g.notify("Local Music: override off (radio station tuned)");
        }
        let engaged = self.is_engaged(in_vehicle, station) || self.override_on;

        // One-time hint when entering a car with nothing bound yet.
        if in_vehicle
            && !self.in_vehicle
            && self.mode == RadioMode::Station
            && self.station_hash == 0
            && !self.unbound_warned
        {
            self.unbound_warned = true;
            self.hint(g, "Local Music: tune to a station and press Ctrl+Up to bind it");
        }

        let prev_engaged = self.engaged;
        self.in_vehicle = in_vehicle;
        self.engaged = engaged;

        if engaged && !prev_engaged {
            send_cmd(g, "play");
        } else if !engaged && prev_engaged {
            send_cmd(g, "pause");
        }
    }

    /// Gate for manual controls: returns true when the radio is selected, otherwise tells the
    /// player why nothing happened.
    fn require_radio(&self, g: &Game<'_>) -> bool {
        if self.engaged {
            return true;
        }
        let hint = match self.mode {
            RadioMode::RadioOff => "Local Music: set the radio wheel to OFF first",
            RadioMode::Station => {
                if self.station_hash == 0 {
                    "Local Music: tune to a station and press Ctrl+Up to bind it"
                } else {
                    "Local Music: tune the radio wheel to your Local Music station first"
                }
            }
        };
        self.hint(g, hint);
        false
    }

    /// Help text; skipped when `show_hints` is off.
    fn hint(&self, g: &Game<'_>, msg: &str) {
        if self.show_hints {
            let _ = g.notify(msg);
        }
    }
}

fn register(m: &mut Mod) {
    m.author("VIper").description(
        "Local music player - plays MP3s from a music folder, only while the radio wheel is on \
         the selected station. Use controller INPUT_CONTEXT button or keyboard.",
    );

    let shared = Rc::new(RefCell::new(Shared::new()));

    // Keyboard hotkeys (all ignored unless the radio is selected)
    {
        let s = shared.clone();
        m.action("music_play_pause", Key::Period, move |g| {
            let mut st = s.borrow_mut();
            if !st.require_radio(g) {
                return Ok(());
            }
            let (_, playing) = read_state(g);
            if playing {
                send_cmd(g, "pause");
                viper::log!("Music paused (keyboard)");
            } else {
                send_cmd(g, "play");
                viper::log!("Music playing (keyboard)");
            }
            let (new_track, _) = read_state(g);
            if !new_track.is_empty() && new_track != st.last_track {
                st.last_track = new_track.clone();
                if st.show_now_playing {
                    let _ = g.notify(&format!("Now Playing: {}", new_track));
                }
            }
            Ok(())
        });
    }

    {
        let s = shared.clone();
        m.action("music_next", Chord::new(Key::Period).shift(), move |g| {
            if !s.borrow().require_radio(g) {
                return Ok(());
            }
            send_cmd(g, "next");
            viper::log!("Music: next track");
            Ok(())
        });
    }

    {
        let s = shared.clone();
        m.action("music_prev", Chord::new(Key::Comma).shift(), move |g| {
            if !s.borrow().require_radio(g) {
                return Ok(());
            }
            send_cmd(g, "prev");
            viper::log!("Music: previous track");
            Ok(())
        });
    }

    // Stop is always allowed.
    m.action("music_stop", Key::Comma, move |g| {
        send_cmd(g, "stop");
        viper::log!("Music stopped");
        Ok(())
    });

    // Bind the station the wheel is currently on as the Local Music station.
    {
        let s = shared.clone();
        m.action("music_bind_station", Chord::new(Key::Up).ctrl(), move |g| {
            let Some(station) = audio::player_radio_station(g) else {
                let _ = g.notify("Get in a vehicle and tune to a station first");
                return Ok(());
            };
            {
                let mut st = s.borrow_mut();
                st.station_hash = station.hash();
                st.mode = RadioMode::Station;
                st.save_settings(g);
                st.poll_radio(g);
            }
            let _ = g.notify(&format!("Local Music bound to station 0x{:08X}", station.hash()));
            Ok(())
        });
    }

    // Override: play outside the radio wheel unless a game station is already playing.
    {
        let s = shared.clone();
        m.action("music_override", Chord::new(Key::Down).ctrl(), move |g| {
            let mut st = s.borrow_mut();
            if st.override_on {
                st.override_on = false;
                st.poll_radio(g);
                let _ = g.notify("Local Music: override off");
                return Ok(());
            }
            let Some((in_vehicle, station)) = wheel_state(g) else {
                return Ok(());
            };
            if st.station_blocks(in_vehicle, station) {
                st.hint(g, "Local Music: switch the radio to OFF or your music station first");
                return Ok(());
            }
            st.override_on = true;
            st.poll_radio(g);
            let _ = g.notify("Local Music: override on");
            Ok(())
        });
    }

    // React immediately when entering/leaving a vehicle.
    {
        let s = shared.clone();
        m.on_game_event(move |g, ev| {
            if matches!(
                ev,
                GameEvent::EnteredVehicle { .. } | GameEvent::LeftVehicle { .. }
            ) {
                s.borrow_mut().poll_radio(g);
            }
            Ok(())
        });
    }

    // Poll the radio wheel, the controller button and track changes
    {
        let s = shared.clone();
        m.on_start(move |g| {
            {
                let mut st = s.borrow_mut();
                st.load_settings(g);
                ensure_bridge(g, st.launch_bridge, st.hide_terminal, st.shuffle, &st.music_folder);
                st.poll_radio(g);
                // The bridge outlives the game: make sure it isn't still playing from last time
                // when the radio isn't selected.
                if !st.engaged {
                    send_cmd(g, "pause");
                }
                viper::log!(
                    "local-music: started (mode={}, station=0x{:08X}, controller_play_pause={}, shuffle={}, show_hints={})",
                    st.mode.as_str(),
                    st.station_hash,
                    st.controller_play_pause,
                    st.shuffle,
                    st.show_hints
                );
            }

            let s_radio = s.clone();
            g.every(RADIO_POLL_MS, move |g| {
                s_radio.borrow_mut().poll_radio(g);
                Ok(Flow::Continue)
            });

            let s_poll = s.clone();
            g.every(POLL_MS, move |g| {
                // Check controller button (INPUT_CONTEXT)
                let pressed = controls::pressed(g, CTRL_PLAY_PAUSE);
                {
                    let mut st = s_poll.borrow_mut();
                    // Edge-detect first so a press while the radio is off doesn't fire later.
                    let just_pressed = pressed && !st.ctrl_was_pressed;
                    st.ctrl_was_pressed = pressed;
                    // Only act in a vehicle (or with the override on), so the context button on
                    // foot is otherwise untouched.
                    if just_pressed
                        && st.controller_play_pause
                        && (st.in_vehicle || st.override_on)
                        && st.require_radio(g)
                    {
                        let (_, playing) = read_state(g);
                        if playing {
                            send_cmd(g, "pause");
                            viper::log!("Music paused (controller)");
                        } else {
                            send_cmd(g, "play");
                            viper::log!("Music playing (controller)");
                        }
                    }
                }

                // Check for track changes (only announce while the radio is selected)
                let (track, _) = read_state(g);
                if !track.is_empty() {
                    let mut st = s_poll.borrow_mut();
                    if track != st.last_track {
                        st.last_track = track.clone();
                        if st.engaged && st.show_now_playing {
                            let _ = g.notify(&format!("Now Playing: {}", track));
                        }
                        viper::log!("Now Playing: {}", track);
                    }
                }
                Ok(Flow::Continue)
            });

            Ok(())
        });
    }
}
