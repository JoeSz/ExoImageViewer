# Building ExoImageViewer

Languages: English · [Magyar](building.hu.md) · [Deutsch](building.de.md)

From an empty system to the finished program: what to install, which commands to run, how long it takes, and what the usual errors mean. Every command for Linux was run like this on a freshly installed system, with version 0.50.0 in January 2027. What is where in the code: [The source code](code.en.md).

- [In short](#in-short)
- [1. Packages](#1-packages): [Ubuntu 26.04](#ubuntu-2604) · [Fedora 44](#fedora-44) · [Arch Linux](#arch-linux)
- [2. The source code](#2-the-source-code)
- [3. Build and start](#3-build-and-start)
- [4. Test](#4-test)
- [5. The finished program](#5-the-finished-program)
- [The program for Windows](#the-program-for-windows)
- [macOS](#macos)
- [The example plugins](#the-example-plugins)
- [How long, how much space](#how-long-how-much-space)
- [Usual errors](#usual-errors)

## In short

1. Install the packages of your system and Rust.
2. Get two folders from GitHub, **side by side**: `exocommon` and `ExoImageViewer`.
3. `cargo build`, then `target/debug/exoimageviewer picture.jpg`.

Plan for 15 GB of free space for a first try and 40 GB if you also want to run the tests.

## 1. Packages

### Ubuntu 26.04

```bash
sudo apt-get update
sudo apt-get install git curl build-essential clang cmake nasm pkg-config zip qt6-base-dev qt6-base-private-dev qt6-svg-dev qt6-svg-plugins qt6-wayland libfontconfig-dev libwayland-dev libxkbcommon-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
. "$HOME/.cargo/env"
```

Ubuntu has libjpeg-turbo 2.1, the program needs 3.0. So it is built in, and **every** `cargo` command on this page needs two additions. The first one holds for the terminal it is typed into:

```bash
export TURBOJPEG_SOURCE=vendor
```

The second one is `--features bundled-jpeg` behind `cargo build` and `cargo test`. The same way works on every other system without libjpeg-turbo 3.

### Fedora 44

```bash
sudo dnf install git gcc-c++ clang cmake nasm pkgconf-pkg-config zip qt6-qtbase-devel qt6-qtbase-private-devel qt6-qtsvg-devel qt6-qtwayland turbojpeg-devel fontconfig-devel wayland-devel libxkbcommon-devel
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
. "$HOME/.cargo/env"
```

### Arch Linux

Also for Garuda, EndeavourOS, CachyOS and the others that are made from it.

```bash
sudo pacman -Syu --needed git rustup base-devel clang cmake pkgconf qt6-base qt6-svg qt6-wayland libjpeg-turbo
rustup default stable
```

A system without a desktop has no font at all; then the tests that draw text fail. `sudo pacman -S ttf-dejavu` is enough for them.

## 2. The source code

```bash
git clone https://github.com/JoeSz/exocommon.git
git clone https://github.com/JoeSz/ExoImageViewer.git
cd ExoImageViewer
```

[exocommon](https://github.com/JoeSz/exocommon) is the part that all Exo programs share: the settings window, the menus, the skins. It has to lie **beside** the folder `ExoImageViewer` and has to be called `exocommon`.

After the first build `git status` may show `Cargo.lock` as changed: `exocommon` is then newer than the version written there. That does no harm. If a newer `exocommon` ever does not fit, take the version that the builds on GitHub use; it stands in [build.yml](../../.github/workflows/build.yml) behind `checkout --quiet`:

```bash
git -C ../exocommon checkout 8f16b05
```

## 3. Build and start

```bash
export QMAKE=/usr/bin/qmake6
cargo build
target/debug/exoimageviewer docs/guide/pictures
```

On Ubuntu:

```bash
export QMAKE=/usr/bin/qmake6 TURBOJPEG_SOURCE=vendor
cargo build --features bundled-jpeg
target/debug/exoimageviewer docs/guide/pictures
```

`QMAKE` says which Qt is meant. If only Qt 6 is installed, it is found without it, too.

The first build takes a few minutes, because all the libraries are compiled as well. After a change only the program itself is built again.

Start the file in `target/debug` itself, not `cargo run`: on Linux the program is a small starter and a library beside it, and `cargo run` alone does not put the library there.

## 4. Test

```bash
cargo build --workspace --bins
cargo test --workspace
```

(Ubuntu: both with `--features bundled-jpeg`.) The first line is needed because the tests start the plugins. No test needs the internet or a screen. At the end no line may say `FAILED`; the few `ignored` ones need something that is not everywhere. More about the tests: [Testing](en.md#testing).

## 5. The finished program

```bash
cargo build --release
bash tools/pack-linux.sh
dist/linux/exoimageviewer/exoimageviewer
```

(Ubuntu: `cargo build --release --features bundled-jpeg`.)

Then there are in `dist/linux`:

- `exoimageviewer/`: the program with its plugins and skins, ready to run. The folder can be moved to any place.
- `exoimageviewer-VERSION-linux-x86_64.tar.gz`: the same, packed.

The package runs on systems with the same or a newer glibc and Qt than the one it was built on. That is why the packages on GitHub are built on Debian 13. The last step of this build needs about 9 GB of memory: close other large programs first.

## The program for Windows

It is made on Linux, too; the packages on GitHub are built in the same way. On Ubuntu 26.04, after the steps above:

```bash
sudo apt-get install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
bash tools/pack-windows.sh
```

Here `--features bundled-jpeg` is not needed: for Windows libjpeg-turbo is always built in. In `dist/windows` there are then `exoimageviewer.exe` with its folder `plugins` and `skins`, and the same as a `.zip`. The `.exe` needs nothing but Windows itself, no Qt.

**Building on Windows itself has not been tried.** If you do it and it works, [tell us how](https://github.com/JoeSz/ExoImageViewer/issues). The program is not signed, so Windows asks before the first start, and with Smart App Control switched on it does not start it at all.

## macOS

GitHub builds the program for macOS; nobody has gone through these steps on a fresh Mac. What is done there, after [Rust](https://rustup.rs) and [Homebrew](https://brew.sh):

```bash
brew install nasm
cargo build --release
bash tools/make-mac-app.sh arm64 out
```

(`x86_64` instead of `arm64` on an Intel Mac.) Qt is not needed.

## The example plugins

In [plugins](../../plugins) there are two small ones to begin with, a source file each. Both do the same: the negative of the selected part, the size and place of the file as a text, and an action that only takes its time. One is a program, the other a library. The program also comes with the finished viewer: **Settings → Plugins → Example plugin**, off until you switch it on.

**The program**, in the folder of the project (`cargo build` without `-p` builds it, too):

```bash
cargo build --release -p example-program
```

The finished file is `target/release/example-program`.

**The library**, without cargo:

```bash
cd plugins/example-library
rustc --edition 2021 -O --crate-type cdylib -o example-library.so main.rs
```

To try one that you have changed: in the viewer **Settings → Plugins → Open folder**, make a folder with the name of the plugin there, and put the finished file and its `plugin.toml` into it. What lies there comes before what came with the program. Then **Check again** and switch it on. How to write your own: [A first plugin](en.md#a-first-plugin) and [Writing a plugin](../plugins.md).

## How long, how much space

Measured on a laptop with 16 threads and 16 GB of memory:

| | Ubuntu 26.04 | Fedora 44 | Arch |
|---|---|---|---|
| Packages, to download / installed | 455 MB / 2.1 GB | 485 MB / 2.0 GB | 394 MB / 1.8 GB |
| Rust and the libraries from crates.io | 2.9 GB | 2.9 GB | 2.8 GB |
| `cargo build`, the first time | 3 ½ min, 10 GB | 3 ½ min, 10 GB | 4 min, 10 GB |
| Tests, with building them | 6 min, 31 GB | 6 min, 31 GB | 7 min, 31 GB |
| `cargo build --release` | 7 ½ min, 3 GB | 7 min, 3 GB | 8 min, 3 GB |
| The program for Windows | 11 ½ min, 3 GB | | |

The gigabytes of the builds are in the folder `target`. `cargo clean` deletes it.

## Usual errors

| What it says | What it means, and what helps |
|---|---|
| `` failed to load manifest for dependency `exocommon` `` | The folder `exocommon` is not beside `ExoImageViewer`, or has another name. See [The source code](#2-the-source-code). |
| `Package 'libturbojpeg' has version '2.1.5', required version is '>= 3.0'` | The libjpeg-turbo of the system is too old, as on Ubuntu. Build with `TURBOJPEG_SOURCE=vendor` and `--features bundled-jpeg`. |
| `` Trying to build turbojpeg from source, but the `cmake` feature is disabled `` | Only the first of the two additions was there: `--features bundled-jpeg` is missing. |
| `"c++" … "cpp_closures.cpp" … exit status: 1` | Qt 6 or its headers were not found. Install the packages of your system from above and set `QMAKE=/usr/bin/qmake6`. Then `cargo clean` once: what was compiled without Qt is otherwise kept. |
| `pack-skins.sh: bsdtar: command not found` | Neither `zip` nor `bsdtar` is installed. Install `zip` and run `tools/pack-linux.sh` again; nothing has to be built anew. |
| `` called `Result::unwrap()` on an `Err` value: NoFont `` | Only in the tests: the system has no font. Install one, for example DejaVu. |

Something else? [Write to us](https://github.com/JoeSz/ExoImageViewer/issues), with the system and the last thirty lines.
