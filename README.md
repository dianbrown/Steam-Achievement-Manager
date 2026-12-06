<p align="center"><img src="assets/sam.png" width="88" height="88" alt=""></p>

<h1 align="center">SAM</h1>

<p align="center">Steam Achievement Manager for Windows</p>

<p align="center"><img src="assets/stack.svg" width="326" alt="Built with Rust 2024 and GPUI for Windows x64"></p>

Find a game by its cover, name or Steam App ID. Open it to see which achievements you've unlocked and edit the statistics that game exposes. Edits stay in the editor until you choose **Save changes**. Protected entries are read-only.

![SAM's cover grid, library search and achievement editor in a demo library](assets/sam-demo.gif)

## Run SAM

1. On a Windows x64 PC, open Steam and sign in.
2. Open a successful build on the [Windows CI page](https://github.com/dianbrown/Steam-Achievement-Manager/actions/workflows/ci.yml?query=branch%3Adev). Download the **sam-windows-exe** artifact and extract `sam.exe`.
3. Run `sam.exe` and select a game. Switch between **Achievements** and **Statistics** to review its data.

## Build from source

Install Rust via rustup, the MSVC C++ build tools and a Windows SDK. Then build and launch SAM from the repository root.

```powershell
cargo build --locked --release --bin sam
.\target\release\sam.exe
```

## Credits

This Rust and GPUI rewrite is maintained by [dianbrown](https://github.com/dianbrown). Thank you to Rick (gibbed) for creating the original Steam Achievement Manager and making its source available. [Original SAM repository](https://github.com/gibbed/SteamAchievementManager) · [Upstream notice](THIRD_PARTY_NOTICES.txt)
