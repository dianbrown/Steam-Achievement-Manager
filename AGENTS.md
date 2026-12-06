# Agent instructions

This repository contains the Windows-only Rust GPUI implementation of Steam Achievements Lab. Releases include the standalone `sal.exe` and a Windows installer.

## Hard rules

- **No code comments.** Do not write comments in authored source code, scripts, workflows, or configuration files. Express intent through naming and structure. Run `python tools/check_no_comments.py` to enforce this rule.
- **No unnecessary Markdown.** Do not create extra `.md` files such as plans, notes, changelogs, or design docs. Keep `AGENTS.md` as the standing instruction file.
- **Linear is project memory.** Record specs, architecture decisions, status updates, and task tracking in Linear issues rather than repository Markdown files.
- **Feature worktrees and branches.** Do feature and fix work in dedicated git worktrees on branches off `dev` (`feat/*`, `feature/*`, `fix/*`, `chore/*`). Merge completed work into `dev`, then promote tested `dev` commits to `main`.
- **Main-gated releases.** Tag releases (`v*`) only from commits reachable on `main`. The release workflow rejects tags that are not ancestors of `origin/main`.
- **Rust formatting and linting.** Run `cargo fmt --all` and keep `cargo clippy --locked --workspace --all-targets -- -D warnings` clean before committing.

## Interface design

- Show the game library and its search results as a responsive grid of landscape Steam artwork. Use modestly rounded corners, consistent gaps and a full-tile click target.
- Use Dream Screen V2 throughout the application. Keep its moving halftone pattern visible between tiles and through the glass panels. Preserve the colors and contrast of the original game artwork.
- Use neutral text for titles, controls, status and the SAL wordmark. Omit eyebrow text, decorative category labels and redundant headings.
- Carry the glass surfaces, spacing and typography through the editor and dialogs. Keep focus, selection and pending edits legible with keyboard or mouse.

## Local verification

Run these checks before committing:

```powershell
python tools/check_no_comments.py --self-test
python tools/check_no_comments.py
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace --all-targets
cargo build --locked --release --bin sal
$env:ISCC = ./tools/install_inno_setup.ps1
python tools/package_release.py --self-test
python tools/package_release.py --out dist
```
