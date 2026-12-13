# GTA VI Local Music Player Mod

Plays local MP3s from `<gamedir>\mods\local-music\music\` in GTA VI, starting its audio bridge
automatically. Maintained by [@Draythianna](https://github.com/Draythianna).

A VIper mod for GTA VI that plays your own MP3 files from a local folder while driving in-game. No Spotify Premium, no internet connection needed — fully offline.

## Features
- 🎵 Plays MP3 files from `mods\local-music\music\`
- ⌨️ Keyboard hotkeys: `.` (play/pause), `Shift+.` i.e. `>` (next), `Shift+,` i.e. `<` (prev), `,` (stop)
- 🎮 Controller support: uses the game's `INPUT_CONTEXT` button (interact button)
- 📺 "Now Playing" notifications in-game
- 🔄 Auto-loops through all tracks
- 📻 Radio wheel integration: music only plays while the wheel is on your chosen station (or Radio OFF) — switching stations or leaving the car pauses it
- 🌐 Fully offline — no API, no account, no Premium needed

## How it works
This mod uses the [VIper modding framework](https://gitlab.com/viper-mods-group/viper) and communicates with a Python companion bridge via files:

1. **In-game mod (Rust DLL)** — handles hotkeys and the radio wheel, sends commands to the bridge. The bridge files are embedded in the DLL: on start it writes `run_bridge.bat`, `local-music-bridge.py` and this README into `mods\local-music\` and starts the bridge with no console window (unless one is already running). The bridge pauses and exits by itself when the game closes.
2. **Bridge (Python script)** — plays MP3s using Windows MCI, reports current track. If Python 3 isn't installed, `run_bridge.bat` asks first (a Yes/No box, which shows even with the console hidden) before installing Python 3.12 for the current user. Choosing No installs nothing, and you're asked again the next time the bridge starts without Python.

## Requirements
- GTA VI (Xbox Series build 1.0.2.1) on PC
- [VIper](https://gitlab.com/viper-mods-group/viper) v0.2.12+
- Windows 10/11
- Python 3.x — if it's missing, `run_bridge.bat` offers to install it and only does so if you say Yes

## Installation
1. Download VIper from [GitLab releases](https://gitlab.com/viper-mods-group/viper/-/releases)
2. Extract `viper.exe` into your GTA VI game folder
3. Copy `local_music_auto.dll` into `<game folder>\mods\`
4. (Optional) Copy `local-music.toml` into `<game folder>\mods\` as `local_music_auto.toml` to change the radio mode or turn off the automatic bridge launch
5. Run `viper.exe` → click Play. On first start the mod extracts the bridge files into `<game folder>\mods\local-music\` and starts the bridge in the background (set `hide_terminal = false` to see its window)
6. Put your MP3 files in `<game folder>\mods\local-music\music\` and restart the bridge (close its window and relaunch the game, or run `run_bridge.bat` yourself)

The extracted `run_bridge.bat` and `local-music-bridge.py` are overwritten with the embedded copies when they differ, so don't edit them there. Set `launch_bridge = false` in `local_music_auto.toml` to start the bridge yourself instead, and `hide_terminal = false` to run it in a visible console window. With the terminal hidden, a bridge that fails to start (for example, no Python and no internet) leaves no visible error; set `hide_terminal = false` to see why. A visible console always waits for a key press when the bridge exits, so you can read its output. Set `show_hints = false` to hide the help hints (such as "tune the radio wheel to your station first"). Set `show_now_playing = false` to turn off the "Now Playing" toasts. Tracks play in random order by default and the next one starts when a track ends; set `shuffle = false` to play them in file-name order.

## Controls
| Key/Button | Action |
|---|---|
| `.` (Period) or Context button | Play / Pause (radio must be selected) |
| `Shift+.` (`>`) | Next track (radio must be selected) |
| `Shift+,` (`<`) | Previous track (radio must be selected) |
| `,` (Comma) | Stop |
| Context button (controller) | Play / Pause in a vehicle or with the override on. Turn it off with `controller_play_pause = false` if a keyboard key is bound to it |
| `Ctrl+↑` | Bind the station the radio wheel is currently on as your Local Music station |
| `Ctrl+↓` | Toggle the override (see below) |

## Radio wheel
Music only plays while you are in a vehicle **and** the radio wheel is on the selected slot. Entering that slot starts the music; tuning to another station or leaving the vehicle pauses it. Play / next / previous are ignored (with an in-game hint) while it isn't selected.

1. Get in a car and tune the wheel to a station you don't otherwise use.
2. Press `Ctrl+↑` to bind it. The choice is saved.
3. Tune to that station any time to listen to your MP3s.

### Override
`Ctrl+↓` plays the music outside the radio wheel — on foot, or in a vehicle with the wheel on OFF or your music station — and keeps the controls working. It never plays over a real game station: pressing it while one is playing shows a hint instead, and tuning to a game station while it's on cancels it and pauses the music.

If you'd rather use the Radio OFF slot, copy `local-music.toml` to `<game folder>\mods\local_music_auto.toml` and set `mode = "off"`.

## Building from source
```sh
cd mods/examples/local-music
cargo build --release
# -> target/x86_64-pc-windows-msvc/release/local_music_auto.dll
```
`run_bridge.bat`, `local-music-bridge.py` and `README.md` in the crate folder are embedded into the DLL at build time, so they must be present when you build.

## Credits
- **VIper modding framework** by [viper-community](https://gitlab.com/viper-mods-group/viper) (GPL-3.0) — the mod loader, Rust SDK, and patcher
- **Anna (𝕯𝖗𝖆𝖞𝖙𝖍𝖎)** (`@draythianna.com`, [Discord](https://discord.com/users/1076323113899409500), [GitHub](https://github.com/Draythianna)) — auto-bridge maintainer & edits
- **DrTai** (`@dr.tai`, [Discord](https://discord.com/users/559276036945084417), [GitHub](https://github.com/whovswho802-lang)) — original Local Music Player author

- **Spotify Radio mod** by viper-community — original IPC protocol and mod structure that this mod is based on, and the radio wheel detection
- **VIctory** (Xbox emulator) by [Marvisak](https://github.com/Marvisak/VIctory) and [trustno1-coder](https://github.com/trustno1-coder/VIctory-NVIDIA)
- **rpf9-audio** by [jaylikesbunda](https://github.com/jaylikesbunda/rpf9-audio) — audio format research
- **AWC_from_RPF9_Extractor** by [Albotterin](https://github.com/Albotterin/AWC_from_RPF9_Extractor) — audio extraction research
- **GTA VI** by Rockstar Games / Take-Two Interactive

## Legal
This mod contains no game code, data, or assets. You need your own legally obtained copy of GTA VI. Not affiliated with, endorsed by, or sponsored by Rockstar Games or Take-Two Interactive.

## Support

[![Buy Me a Coffee](https://img.shields.io/badge/Buy%20Me%20a%20Coffee-whovswho80g-yellow?style=for-the-badge&logo=buymeacoffee&logoColor=white)](https://buymeacoffee.com/whovswho80g)

**Buy Me a Coffee:** https://buymeacoffee.com/whovswho80g

## License
GPL-3.0-or-later (same as VIper)


