# Русские шашки и уголки

[![CI](https://github.com/zxwild/rucheckers/actions/workflows/ci.yml/badge.svg)](https://github.com/zxwild/rucheckers/actions/workflows/ci.yml)
[![GitHub Pages](https://github.com/zxwild/rucheckers/actions/workflows/pages.yml/badge.svg)](https://github.com/zxwild/rucheckers/actions/workflows/pages.yml)

Русские шашки и уголки против компьютера на Rust (`eframe`/`egui`). Работают прямо в браузере через WebAssembly, а также как автономное десктопное приложение на Linux, macOS и Windows.

**[▶ Играть в браузере (Web / WASM)](https://zxwild.github.io/rucheckers/)**

*English version: [README.md](README.md).*

## Возможности

- **Две игры:** официальные правила русских шашек (включая турецкий удар и все пять условий автоматической ничьей) и ортогональные уголки 3×4 ([правила](docs/ugolki-rules.md)).
- **10 уровней сложности:** независимые движки для каждой игры; расчёт выполняется в фоновом потоке на десктопе и в отдельном Web Worker в браузере.
- **Дерево вариантов и PDN:** просмотр истории, создание вариантов, сохранение и загрузка партий в формате PDN.
- **Процедурная графика и звук:** 6 тем оформления доски (включая 5 процедурных пород дерева), отключаемые спецэффекты и синтезированные звуки — без внешних медиафайлов.
- **12 языков интерфейса:** Русский, English, Deutsch, Español, Français, Italiano, Português, Türkçe, Bahasa Indonesia, 简体中文, 日本語, 한국어.

## Скриншоты

![Русские шашки](docs/screenshots/draughts.png)

*Русские шашки — запись партии, выделение шашки и доступные ходы.*

![Уголки](docs/screenshots/ugolki.png)

*Уголки — дома 3×4, счётчики дошедших шашек, обычные ходы и цепочки прыжков.*

![Настройки и деревянная доска](docs/screenshots/settings.png)

*Вкладка настроек и процедурная деревянная доска («Бук и красное дерево»).*

## Сборка и запуск

Требуется Rust **1.85** или новее ([rustup.rs](https://rustup.rs)).

### Web (WebAssembly)

Установите таргет `wasm32` и сборщик [Trunk](https://trunkrs.dev):

```bash
rustup target add wasm32-unknown-unknown
cargo install --locked trunk
```

Запуск локального dev-сервера:

```bash
trunk serve
```

Сборка release-бандла в каталог `dist/` (с относительными путями — подходит для GitHub Pages и любого статического хостинга):

```bash
trunk build --release --public-url ./
```

### Linux

Установите системные пакеты для сборки:

| Дистрибутив | Команда |
| --- | --- |
| Ubuntu / Debian / Linux Mint | `sudo apt install build-essential pkg-config libasound2-dev` |
| Fedora | `sudo dnf install gcc pkgconf-pkg-config alsa-lib-devel` |
| Arch Linux / Manjaro | `sudo pacman -S --needed rust gcc pkgconf alsa-lib` |
| openSUSE Tumbleweed | `sudo zypper install gcc pkgconf-pkg-config alsa-devel` |

Сборка и запуск (поддерживаются Wayland и X11):

```bash
cargo build --release
./target/release/rucheckers
```

Опциональная установка в меню приложений (`~/.local`, поддерживаются `PREFIX=/usr/local` и `--uninstall`):

```bash
tools/install-linux.sh
```

### macOS

Установите Xcode Command Line Tools (`xcode-select --install`), затем соберите и запустите:

```bash
cargo build --release
./target/release/rucheckers
```

Сборка и установка `.app`-бандла (поддерживаются `--universal`, `--dmg`, `--install`, `--uninstall`):

```bash
tools/build-macos-app.sh --install
```

### Windows

Установите Rust вместе с Microsoft C++ Build Tools (через `rustup-init.exe`), затем:

```powershell
cargo build --release
.\target\release\rucheckers.exe
```

На выходе получается один автономный `.exe` со статической линковкой CRT и встроенным значком.

### Открытие партии из командной строки

```bash
./target/release/rucheckers game.pdn
```

## Управление

| Действие | Управление |
| --- | --- |
| Выбор и ход шашкой | Клик по шашке и целевой клетке или перетаскивание |
| Снять выделение / отменить взятие | Правая кнопка мыши или `Esc` |
| Навигация по ходам и вариантам | `←` `→` (ходы), `↑` `↓` (варианты), `Home` / `End` |
| Продолжить с просматриваемой позиции | `Space` |
| Скрыть или показать боковую панель | `F9` |
| Новая партия / Открыть / Сохранить | `Ctrl+N` / `Ctrl+O` / `Ctrl+S` (`Cmd` на macOS) |

## Тесты и проверки

```bash
# Модульные и интеграционные тесты
cargo test

# Проверки clippy (десктоп и wasm32)
cargo clippy --all-targets -- -D warnings
cargo clippy --target wasm32-unknown-unknown --lib --bins -- -D warnings
```
