# Changelog

Public releases are v0.1.1, v0.1.2, v0.1.3, v0.1.4 and v0.1.5. The four-part versions (v0.1.1.1, v0.1.2.2 and so on) are the steps in between.

## v0.1.6

- **Cross-launcher (`viper.exe` & `viper.asi` inside VODKA / VIctory / Darner / external launchers) multi-root discovery**:
  - Automatically discovers your bridge folder (`run_bridge.bat` / `game.pid`) and music folder (`mods\local-music\music`) across the process executable directory, runtime command-line game directory, VIper Launcher's saved game directory (`.viper-update-state.toml` / launcher configs), `%VIPER_HOME%` / `%LOCALAPPDATA%\VIper`, `%VIPER_MODS_DIR%`, and the current working directory.
  - Prioritizes the first root that actually contains audio tracks (`.mp3`, `.wav`, `.wma`), then the first existing folder, then a writable default, and logs the resolved path and all searched roots.
  - Passes the resolved `music_dir=` to `local-music-bridge.py` via `config.txt` (with matching multi-root fallback discovery inside the bridge script and safe scanning for paths containing brackets).
- Added an optional **Music folder** setting (`music_folder`) in `local_music_auto.ui.html` so you can point directly to any custom folder on your PC (or leave blank for automatic discovery).

## v0.1.5

(Automatic) loads bridge, plays local music in `<gamedir>\mods\local-music\music`. `Ctrl+Up` binds to radio (may want to mute media/music), `Ctrl+Down` forces mode walking, `.` play/pause, `Shift+.` next, `Shift+,` previous, `,` stop.

- The skip and stop keys moved off the arrow keys. The game uses the arrows for its own radio controls, so pressing them changed the station and stopped the music. Next is now `Shift+.` (`>`), previous is `Shift+,` (`<`), and stop is `,`. Play/pause is still `.`. `Ctrl+Up` and `Ctrl+Down` are unchanged.
- New `controller_play_pause` setting (on by default) and a "Context button plays/pauses" switch in the settings panel. The mod treats the game's context control (`INPUT_CONTEXT`) as a play/pause button. On keyboard and mouse that control can be a key, such as the right arrow (character switch), so pressing it paused and resumed the music. Turn the setting off to ignore it.

## v0.1.4

(Automatic) loads bridge, plays local music in `<gamedir>\mods\local-music\music`. `Ctrl+Up` binds to radio (may want to mute media/music), `Ctrl+Down` forces mode walking, `Shift`+arrow keys right and left skip songs, `Shift`+down off. Now asks before installing Python.

- Python is no longer installed automatically. If Python 3 isn't found, `run_bridge.bat` asks first with a Yes/No message box, which shows even with the terminal hidden. Yes downloads and installs Python 3.12 for the current user, as before. No installs nothing, and the question comes back the next time the bridge starts without Python.
- With the terminal hidden, a failed Python download or install now shows an OK message box instead of failing silently.
- Build and store packaging: added `.cargo/config.toml` (links the DLL with no entry point, which VIper requires), `viper-mod.toml`, and VIper as a pinned git dependency. The library and DLL are now named `local_music_auto`.
- The settings panel and docs now use `local_music_auto.toml` and `local_music_auto.dll`, so the panel saves to the file the mod actually reads.

## v0.1.3

(Automatic) loads bridge, plays local music in `<gamedir>\mods\local-music\music`. `Ctrl+Up` binds to radio (may want to mute media/music), `Ctrl+Down` forces mode walking, `Shift`+arrow keys right and left skip songs, `Shift`+down off.

- Next, previous and stop now need `Shift`: `Shift+→`, `Shift+←`, `Shift+↓`. Plain arrow keys no longer touch the music, so browsing menus doesn't skip songs.
- New `show_hints` setting (on by default). Turn it off to hide help hints such as "tune the radio wheel to your Local Music station first". Confirmations are not affected.
- New "Show help hints" switch in the settings panel.

## v0.1.2.2

- Shuffle, on by default (`shuffle = true`). The first track is random, every track plays once before any repeats, and a new round never starts with the track that just played. `Previous` steps back through the shuffled order. Set `shuffle = false` for file-name order.
- The next track now starts by itself when one ends, in both shuffle and file-name order.
- The mod writes `mods\local-music\config.txt`, and the bridge re-reads it when it changes.
- New "Shuffle" switch in the settings panel.

## v0.1.2.1

- New `show_now_playing` setting (on by default). Turn it off to hide the "Now Playing: ..." toast when the track changes.
- New "Show 'Now Playing' toasts" switch in the settings panel.
- With the bridge console visible (`hide_terminal = false`), `run_bridge.bat` always waits for a key press when the bridge exits, so you can read its output. The hidden bridge still exits without waiting.

## v0.1.2

(Automatic) loads bridge, plays local music in `<gamedir>\mods\local-music\music`. `Ctrl+Up` binds to radio (may want to mute media/music), `Ctrl+Down` forces mode walking, arrow keys right and left skip songs, down off, now with UI settings.

- New settings panel (`local_music.ui.html`, placed in `mods\` next to `local_music.dll`) with switches for starting the bridge automatically and hiding the terminal, a "Play music when" dropdown (bound station or Radio OFF) and a box for the bound station hash.
- The panel saves to `mods\local_music.toml`.

## v0.1.1.2

- New `hide_terminal` setting (on by default). The bridge starts with no console window. Set it to `false` to see its terminal, for example to find out why it failed to start.

## v0.1.1.1

- The bridge now pauses and exits when the game closes. The mod writes the game's process id to `mods\local-music\game.pid` and the bridge watches that process, stopping the music and releasing the audio when it ends. A stale pid left from an earlier run is ignored.
- The bridge accepts a `quit` command that does the same.
- `run_bridge.bat` no longer waits for a key press after a normal exit.

## v0.1.1

(Automatic) loads bridge, plays local music in `<gamedir>\mods\local-music\music`. `Ctrl+Up` binds to radio (may want to mute media/music), `Ctrl+Down` forces mode walking, arrow keys right and left skip songs, down off.

- Music plays only while the radio wheel is on the selected station (or Radio OFF), and only in a vehicle.
- `Ctrl+Up` binds the station the wheel is on. `Ctrl+Down` is the override that plays outside the radio wheel and never over a real game station.
- The bridge files are embedded in the mod. On start it writes `run_bridge.bat` and `local-music-bridge.py` into `mods\local-music\` and starts the bridge.
- Keys: `.` play/pause, `→` next, `←` previous, `↓` stop.
