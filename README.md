# Russian Draughts and Ugolki

[![CI](https://github.com/zxwild/rucheckers/actions/workflows/ci.yml/badge.svg)](https://github.com/zxwild/rucheckers/actions/workflows/ci.yml)
[![GitHub Pages](https://github.com/zxwild/rucheckers/actions/workflows/pages.yml/badge.svg)](https://github.com/zxwild/rucheckers/actions/workflows/pages.yml)

Russian draughts (shashki) and Ugolki against the computer, written in Rust (`eframe`/`egui`). Works both in the browser via WebAssembly and as a standalone desktop app on Linux, macOS, and Windows.

**[▶ Play in the browser (Web / WASM)](https://zxwild.github.io/rucheckers/)**

*Русская версия: [README.ru.md](README.ru.md).*

## Features

- **Two games:** official Russian draughts (including the Turkish strike and all five automatic draw rules) and 12-piece orthogonal Ugolki ([rules](docs/ugolki-rules.md), in Russian).
- **10 difficulty levels:** independent AI engines for each game; search runs in a background thread on desktop and in a dedicated Web Worker in the browser.
- **Game tree & PDN:** branch variations, step through history, and save/load games in PDN format.
- **Procedural visuals & audio:** 6 board themes (including 5 procedural wood styles), optional capture/promotion effects, and synthesized wooden sound effects — no external media assets.
- **12 languages:** English, Русский, Deutsch, Español, Français, Italiano, Português, Türkçe, Bahasa Indonesia, 简体中文, 日本語, 한국어.

## Screenshots

![Russian Draughts gameplay](docs/screenshots/draughts.png)

*Russian Draughts — move history, selection highlights, and legal targets.*

![Ugolki gameplay](docs/screenshots/ugolki.png)

*Ugolki — 3×4 homes, progress counters, single steps, and jump-chain targets.*

![Settings and procedural wooden board](docs/screenshots/settings.png)

*Settings panel and procedural wooden board ("Beech and mahogany").*

## Building and Running

Requires Rust **1.85** or newer ([rustup.rs](https://rustup.rs)).

### Web (WebAssembly)

Install the `wasm32` target and [Trunk](https://trunkrs.dev):

```bash
rustup target add wasm32-unknown-unknown
cargo install --locked trunk
```

Run a local development server:

```bash
trunk serve
```

Build a production bundle (outputs static files to `dist/` with relative URLs, ready for GitHub Pages or any static host):

```bash
trunk build --release --public-url ./
```

### Linux

Install build dependencies:

| Distribution | Command |
| --- | --- |
| Ubuntu / Debian / Linux Mint | `sudo apt install build-essential pkg-config libasound2-dev` |
| Fedora | `sudo dnf install gcc pkgconf-pkg-config alsa-lib-devel` |
| Arch Linux / Manjaro | `sudo pacman -S --needed rust gcc pkgconf alsa-lib` |
| openSUSE Tumbleweed | `sudo zypper install gcc pkgconf-pkg-config alsa-devel` |

Build and run (supports both Wayland and X11):

```bash
cargo build --release
./target/release/rucheckers
```

Optional desktop menu installation (`~/.local`, or pass `PREFIX=/usr/local` / `--uninstall`):

```bash
tools/install-linux.sh
```

### macOS

Install Xcode Command Line Tools (`xcode-select --install`), then build and run:

```bash
cargo build --release
./target/release/rucheckers
```

To build and install a `.app` bundle (supports `--universal`, `--dmg`, `--install`, `--uninstall`):

```bash
tools/build-macos-app.sh --install
```

### Windows

Install Rust with the Microsoft C++ Build Tools (via `rustup-init.exe`), then:

```powershell
cargo build --release
.\target\release\rucheckers.exe
```

Produces a single self-contained `.exe` with static CRT linking and an embedded icon.

### Opening a PDN file from the command line

```bash
./target/release/rucheckers game.pdn
```

## Controls

| Action | Input |
| --- | --- |
| Select / move piece | Click piece then target square, or drag |
| Cancel selection / unfinished capture | Right click or `Esc` |
| Navigate moves / variations | `←` `→` (moves), `↑` `↓` (variations), `Home` / `End` |
| Continue from viewed position | `Space` |
| Toggle side panel | `F9` |
| New game / Open / Save | `Ctrl+N` / `Ctrl+O` / `Ctrl+S` (`Cmd` on macOS) |

## Tests and Checks

```bash
# Unit and integration tests
cargo test

# Lints (desktop and wasm32)
cargo clippy --all-targets -- -D warnings
cargo clippy --target wasm32-unknown-unknown --lib --bins -- -D warnings
```
