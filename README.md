# Echopad

A modern Windows soundboard in Rust ([GPUI](https://www.gpui.rs)). Add audio files or whole folders, click a card or press its global hotkey, and the sound plays on the output device you picked. Give each sound an image so it is easy to spot.

## Features
- Add files or folders (mp3, wav, ogg, flac). Folders are **watched**: new files appear automatically, deleted ones disappear.
- Click a card or press its global hotkey (works while Echopad is in the tray).
- Per-sound image, output device picker, volume, **Stop all** (with its own hotkey).
- Each card's ☰ menu: rename, set/remove image, set/remove hotkey, remove sound. Rename works like a normal text field (arrows, Home/End, Shift/Ctrl selection, Ctrl+A/C/X/V/Z/Y); Enter or a click outside saves, Esc cancels. Global hotkeys are paused while renaming.
- While a sound plays, the card's border fills clockwise like a progress bar.
- Closing the window keeps Echopad running in the system tray; use the tray menu to show or quit.

## Hotkeys
Open a card's ☰ menu and pick **Set hotkey…** (or click **Set key** next to **Stop all**), then press a combo. The hotkey shows as a label in the card's bottom-right corner; remove it (or the image) from the same menu. Esc cancels, Backspace clears. Letters and digits need a modifier; F-keys work bare.

## Build (on Windows)
1. Install Rust (MSVC toolchain) and Visual Studio Build Tools ("Desktop development with C++").
2. `cargo run --release` -> `target\release\echopad.exe`

First build is slow (GPUI is a git dependency, pinned to Zed tag `v0.233.10`).

## Releases
Cut a release from GitHub: **Actions → Cut release → Run workflow**, enter the version (e.g. `0.2.1`). It bumps `Cargo.toml`/`Cargo.lock` on `main`, tags `vX.Y.Z`, builds the Windows exe, and publishes the release with the exe attached (only after the build succeeds). The app compares its `Cargo.toml` version to the latest release, so always release through this workflow; the build fails if the tag does not match.

For a test build without releasing, run **Release build** by hand from the Actions tab; the exe is kept as a workflow artifact.

## Data
Config: `%APPDATA%\echopad\config.json`.

## Development
- `cargo test` runs the platform-independent tests (config, library, watcher, hotkey parsing) and works in WSL/Linux.
- Regenerate the icon: `python3 tools/make_icon.py assets/icon.ico`.
