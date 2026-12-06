<p align="center"><img src="assets/sal.png" width="88" height="88" alt=""></p>

<h1 align="center">SAL</h1>

<p align="center">Steam Achievements Lab for Windows</p>

<p align="center"><img src="assets/stack.svg" width="326" alt="Built with Rust 2024 and GPUI for Windows x64"></p>

Find a game by its cover, name or Steam App ID. Open it to see which achievements you've unlocked and edit the statistics that game exposes. Edits stay in the editor until you choose **Save changes**. Protected entries are read-only.

![Steam Achievements Lab browsing real games and opening the achievement editor](assets/sal-demo.gif)

## Install on Windows

1. Download [SAL Setup for Windows x64](https://github.com/dianbrown/Steam-Achievement-Manager/releases/latest/download/SAL-Setup-x64.exe) and run the installer.
2. Open Steam and sign in. Launch **Steam Achievements Lab** from the Start menu.
3. Choose a game, then open **Achievements** or **Statistics**. Review your edits before saving them to Steam.

Prefer a portable copy? Download [sal.exe](https://github.com/dianbrown/Steam-Achievement-Manager/releases/latest/download/sal.exe) and run it directly.

## Build from source

Install Rust via rustup, the MSVC C++ build tools and a Windows SDK. Then build and launch SAL from the repository root.

```powershell
cargo build --locked --release --bin sal
.\target\release\sal.exe
```

## Credits

Steam Achievements Lab is a Rust and GPUI rewrite maintained by [dianbrown](https://github.com/dianbrown). Thank you to Rick (gibbed) for creating the original Steam Achievement Manager and making its source available. [Original SAM repository](https://github.com/gibbed/SteamAchievementManager) · [Upstream notice](THIRD_PARTY_NOTICES.txt)
