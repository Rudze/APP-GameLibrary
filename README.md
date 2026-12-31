<h2 align="center">
Game Library
</h2>

---

<div align="center">
<img alt="Game Library banner" src="./assets_readme/images/background.png" />
</div>

<br/>

<div align="center">

<a href="https://forthebadge.com"><img alt="Built with love" src="https://forthebadge.com/images/badges/built-with-love.svg" height="35" /></a> &nbsp;
<a href="https://www.rust-lang.org"><img alt="Rust" src="https://img.shields.io/badge/Rust-000000?style=for-the-badge&logo=rust&logoColor=white" height="35" /></a> &nbsp;
<a href="https://www.apple.com/macos"><img alt="macOS" src="https://img.shields.io/badge/macOS-000000?style=for-the-badge&logo=apple&logoColor=white" height="35" /></a> &nbsp;
<a href="https://www.microsoft.com/windows"><img alt="Windows" src="https://img.shields.io/badge/Windows-0078D4?style=for-the-badge&logo=windows&logoColor=white" height="35" /></a>

</div>

---

## About the Project

This project is a **minimal game launcher** for **macOS** and **Windows**, made to be used from the couch with a **controller**.

The main goal is to keep it **ultra simple**: one page with all games, **last played first**, and the right **Eglantine** profile and controller setup for whoever is playing.

It is written in **Rust** with **egui** and **SDL3**, in an **Apple-style black** interface.

---

## Features

* ✅ **One page**: every game, sorted by **last launched**
* ✅ **Eglantine** (Switch 2 emulator, fork of Eden) games: same list, names and icons as in the emulator, without updates and DLC
* ✅ **Lichii** (another fork of Eden, delivered with its games): same profiles and controller setup, its `games` folder is found even after moving it
* ✅ **FullDex** (Pokémon games of the GBA, DS and 3DS in widescreen): its `roms` folder, each game starts directly
* ✅ **Discord button** on the games page (Y on the controller)
* ✅ **Sound button** (LB on the controller, Windows only): pick the speakers and the microphone of every app at once, Discord included
* ✅ **"Who's playing?"**: Eglantine user profiles are read from the emulator, the game starts with the chosen one (`-u`)
* ✅ **Animal Crossing: one island per user**: pick the island before playing, with safety copies
* ✅ **Controller setup in the app**: remap the Switch buttons, the config is written to the emulator (`qt-config.ini`) before each game, one player per connected controller (the one that starts the game is player 1)
* ✅ **Controller hints** shown only when a controller is plugged in
* ✅ **Power menu** (Select button): sleep, restart, shut down, like in Steam Big Picture
* ✅ **Console mode** (off by default): starts with the computer and comes back fullscreen on the games page after sleep or unlock
* ✅ **Steam** and **Riot** games, and **any app** added by hand
* ✅ **Navigation sounds**, made by the app, can be turned off in the settings
* ✅ **Animated covers**: GIF, WebP and APNG, paused while a game is in front
* ✅ **Search on demand**: games are only looked for when you press the button in the settings

---

## Project Structure

```text
APP-GameLibrary/
├── src/
│   ├── main.rs       # Window setup and library loading
│   ├── app.rs        # UI: games page, profile picker, settings
│   ├── theme.rs      # Apple-style black theme
│   ├── model.rs      # Games, controller layout, JSON storage
│   ├── ambient.rs    # Blurred background of the games page
│   ├── anim.rs       # Animated covers
│   ├── eglantine.rs  # Eglantine and Lichii folders, profiles and controller config
│   ├── fulldex.rs    # FullDex games search and launch
│   ├── scan.rs       # Steam and emulator games search
│   ├── nca.rs        # Tells Switch games from updates and DLC
│   ├── riot.rs       # Riot games search and launch
│   ├── launcher.rs   # Starts Steam, Riot, emulator and other games, opens Discord
│   ├── islands.rs    # Animal Crossing: one island per user
│   ├── audio.rs      # Sound output and microphone of the computer (Windows)
│   ├── sound.rs      # Navigation sounds
│   ├── system.rs     # Power actions, start at login, wake / unlock detection
│   └── gamepad.rs    # Controllers through SDL3
├── assets/           # App icon, Discord logo
├── packaging/        # Windows installer, Linux AppImage and .desktop
├── tools/            # Icon generator
├── build.sh          # Builds and installs the macOS app
└── .github/          # Release (semantic-release + binaries) and build workflows
```

---

## Installation

### Download

Ready-to-use builds are attached to every **[release](https://github.com/Rudze/APP-GameLibrary/releases/latest)**:

* **Windows**: `game-library-windows-x64-setup.exe` (installer) or `game-library-windows-x64-portable.zip`
* **Linux**: `game-library-linux-x86_64.AppImage` (any distribution) or `game-library_*_amd64.deb` (Debian / Ubuntu)
* **macOS**: `game-library-macos-arm64.zip` (Apple Silicon)

### Build from source

* **Rust** (stable) and **CMake**
* Linux: `libgtk-3-dev libxkbcommon-dev libudev-dev`

```bash
git clone https://github.com/Rudze/APP-GameLibrary
cd APP-GameLibrary
./build.sh            # macOS: builds and installs Game Library.app in /Applications
cargo run --release   # Windows / Linux
```

Controls: **A** play, **B** back, **X** details, **Y** Discord, **LB** sound and microphone, **Start** settings, **Select** power menu, **F11** fullscreen.

---

## Example Use Cases

* 🎮 One launcher on the living-room PC or Mac for **Eglantine games**
* 👥 Several players sharing one machine, each with their **own Eglantine profile**

---

## Contact

If you have any questions, feel free to reach out at contact@rudydavid.fr

---

### Show Your Support

Give a ⭐ if you like this project!
