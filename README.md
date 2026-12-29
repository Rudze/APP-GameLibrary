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

This project is a **Steam Big Picture–style game library** for **macOS** and **Windows**, made to be used from the couch with a **controller**.

The main goal is to gather **Steam games**, **emulator games** and **any other game** in one place, and to let each player pick **their own emulator profile** before playing.

It is written in **Rust** with **egui**, so it is a single light binary with no runtime to install.

---

## Features

* ✅ **TV mode**: fullscreen cover grid, categories (All, Favorites, Recent, Steam, one per emulator, Manual)
* ✅ **Controller navigation** (Xbox, PlayStation, Switch pads) and keyboard
* ✅ **Automatic Steam detection** across all Steam libraries, with covers from Steam
* ✅ **Emulators**: ROM folders scanned by extension, custom launch arguments (`{rom}`, `{rom_dir}`)
* ✅ **Player profiles** per emulator: a **"Who's playing?"** screen before launch, last profile remembered
* ✅ **Manual games**: any `.exe` or `.app`, with custom name and cover
* ✅ **Favorites**, hidden games and recently played

---

## Project Structure

```text
APP-GameLibrary/
├── src/
│   ├── main.rs       # Window setup and library loading
│   ├── app.rs        # UI: library grid, profile picker, settings
│   ├── model.rs      # Games, emulators, profiles, JSON storage
│   ├── scan.rs       # Steam and ROM folder detection
│   ├── launcher.rs   # Starts Steam games, emulators and executables
│   └── gamepad.rs    # Controller input
├── assets/           # App icon
├── tools/            # Icon generator
├── build.sh          # Builds and installs the macOS app
└── .github/          # Release (semantic-release + binaries) and build workflows
```

---

## Installation

### Requirements

* **macOS** or **Windows**
* **Rust** (stable) to build from source, or a binary from the **Releases** page

### Setup

```bash
git clone https://github.com/Rudze/APP-GameLibrary
cd APP-GameLibrary
./build.sh            # macOS: builds and installs Game Library.app in /Applications
cargo run --release   # Windows or quick run
```

Controls: **A** play, **B** back, **X** details, **Y** favorite, **LB / RB** category, **Start** settings, **F11** fullscreen.

---

## Example Use Cases

* 🎮 One launcher on the living-room PC or Mac for **Steam and emulators**
* 👥 Several players sharing one machine, each with their **own emulator save profile**
* 📦 Keeping games installed outside Steam in the **same library**

---

## Roadmap

* 🔥 Presets for common emulators
* 🌐 Automatic covers for emulator games
* 🚀 Epic Games and GOG detection

---

## Contact

If you have any questions, feel free to reach out at contact@rudydavid.fr

---

### Show Your Support

Give a ⭐ if you like this project!
