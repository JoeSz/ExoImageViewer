# ExoImageViewer

[Magyar](README.hu.md)

![The main window](docs/guide/pictures/main-en.webp)

| Improving a picture | Drawing on a picture | Many pictures at once |
|---|---|---|
| ![Improving a picture](docs/guide/pictures/adjust-en.webp) | ![Drawing on a picture](docs/guide/pictures/draw-en.webp) | ![Many pictures at once](docs/guide/pictures/batch-en.webp) |

A fast image viewer for Linux, Windows and macOS, written in Rust with [Slint](https://slint.dev). It shows pictures (HEIC of iPhones, too),
animations, SVG, PDF and RAW files, crops, improves and converts them, draws on them, processes many at once, and takes
screenshots of all monitors at once in their real pixels.

**User guide:** [English](docs/guide/en.md) · [Magyar](docs/guide/hu.md) · [Deutsch](docs/guide/de.md)

The program speaks English, German and Hungarian. It is under development, but usable.

## Download

On the [releases page](https://github.com/JoeSz/ExoImageViewer/releases/latest):

| System | File |
|---|---|
| Windows 10 / 11 | `exoimageviewer-VERSION-windows-x86_64.exe` |
| Linux, with the Qt 6 of the system | `exoimageviewer-VERSION-linux-x86_64.tar.gz` |
| Linux, everything in one file | `exoimageviewer-VERSION-linux-x86_64.AppImage` |
| macOS (Apple / Intel) | `exoimageviewer-VERSION-macos-arm64.zip` / `…-x86_64.zip` |

- **Linux:** unpack the `.tar.gz` and start `exoimageviewer`; `exoimageviewer.app` has to stay beside it. The AppImage has to
  be made executable first (`chmod +x FILE`). Both need glibc 2.41 or newer (Debian 13, Fedora 42, Ubuntu 25.04,
  Arch …). If Qt 6 is missing, a window tells what to install.
- **Windows, macOS:** the files are not signed. The system may ask at the first start; Windows with Smart App Control may
  refuse to start it. The macOS version is built automatically and nobody has tried it yet.

## Building

Arch Linux:

```bash
sudo pacman -S --needed rustup base-devel clang cmake pkgconf qt6-base qt6-svg qt6-wayland libjpeg-turbo
rustup default stable
QMAKE=/usr/bin/qmake6 cargo build --release
tools/pack-linux.sh          # dist/linux/exoimageviewer/ (two files) and the .tar.gz
```

While working on it: `cargo build`, then `target/debug/exoimageviewer` (on Linux `cargo run` alone does not put the program library
beside the starter).

Debian, Windows, macOS and the AppImage: see [.github/workflows/build.yml](.github/workflows/build.yml).

## Source

- `ui/*.slint`: the windows; `ui/tr.slint`: texts used from Rust.
- `src/lib.rs` starts the program, `src/app.rs` connects the windows, `src/main.rs` and `src/starter.rs` are the file that is clicked.
- `lang/LANGUAGE/LC_MESSAGES/exoimageviewer.po`: translations, compiled into the program.
- `docs/guide/*.md`: the user guide. `exoimageviewer --write-guide docs/guide` makes the web pages out of it.

## License

GPL-3.0-or-later ([LICENSE](LICENSE)). The Papirus icons are under GPL-3.0 ([ui/icons/papirus](ui/icons/papirus)).
