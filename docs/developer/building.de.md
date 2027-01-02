# ExoImageViewer bauen

Sprachen: [English](building.en.md) · [Magyar](building.hu.md) · Deutsch

Vom leeren System bis zum fertigen Programm: was Sie installieren, welche Befehle Sie brauchen, wie lange es dauert und was die üblichen Fehler bedeuten. Jeder Befehl für Linux wurde genau so auf einem frisch installierten System ausgeführt, mit Version 0.50.0 im Januar 2027. Was wo im Code steht: [Der Quellcode](code.de.md).

- [Kurz gesagt](#kurz-gesagt)
- [1. Pakete](#1-pakete): [Ubuntu 26.04](#ubuntu-2604) · [Fedora 44](#fedora-44) · [Arch Linux](#arch-linux)
- [2. Der Quellcode](#2-der-quellcode)
- [3. Bauen und starten](#3-bauen-und-starten)
- [4. Testen](#4-testen)
- [5. Das fertige Programm](#5-das-fertige-programm)
- [Das Programm für Windows](#das-programm-für-windows)
- [macOS](#macos)
- [Die Beispiel-Erweiterungen](#die-beispiel-erweiterungen)
- [Wie lange, wie viel Platz](#wie-lange-wie-viel-platz)
- [Übliche Fehler](#übliche-fehler)

## Kurz gesagt

1. Installieren Sie die Pakete Ihres Systems und Rust.
2. Holen Sie zwei Ordner von GitHub, **nebeneinander**: `exocommon` und `ExoImageViewer`.
3. `cargo build`, dann `target/debug/exoimageviewer bild.jpg`.

Rechnen Sie mit 15 GB freiem Platz für den ersten Versuch und mit 40 GB, wenn Sie auch die Tests ausführen.

## 1. Pakete

### Ubuntu 26.04

```bash
sudo apt-get update
sudo apt-get install git curl build-essential clang cmake nasm pkg-config zip qt6-base-dev qt6-base-private-dev qt6-svg-dev qt6-svg-plugins qt6-wayland libfontconfig-dev libwayland-dev libxkbcommon-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
. "$HOME/.cargo/env"
```

Ubuntu hat libjpeg-turbo 2.1, das Programm braucht 3.0. Darum wird es hier eingebaut, und **jeder** `cargo`-Befehl auf dieser Seite braucht zwei Zusätze. Der erste gilt für das Terminal, in das Sie ihn eingeben:

```bash
export TURBOJPEG_SOURCE=vendor
```

Der zweite ist `--features bundled-jpeg` hinter `cargo build` und `cargo test`. Genauso geht es auf jedem anderen System ohne libjpeg-turbo 3.

### Fedora 44

```bash
sudo dnf install git gcc-c++ clang cmake nasm pkgconf-pkg-config zip qt6-qtbase-devel qt6-qtbase-private-devel qt6-qtsvg-devel qt6-qtwayland turbojpeg-devel fontconfig-devel wayland-devel libxkbcommon-devel
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
. "$HOME/.cargo/env"
```

### Arch Linux

Auch für Garuda, EndeavourOS, CachyOS und die anderen, die darauf aufbauen.

```bash
sudo pacman -Syu --needed git rustup base-devel clang cmake pkgconf qt6-base qt6-svg qt6-wayland libjpeg-turbo
rustup default stable
```

Ein System ohne Desktop hat gar keine Schrift; dann schlagen die Tests fehl, die Text zeichnen. Für sie genügt `sudo pacman -S ttf-dejavu`.

## 2. Der Quellcode

```bash
git clone https://github.com/JoeSz/exocommon.git
git clone https://github.com/JoeSz/ExoImageViewer.git
cd ExoImageViewer
```

[exocommon](https://github.com/JoeSz/exocommon) ist der gemeinsame Teil aller Exo-Programme: das Einstellungsfenster, die Menüs, die Skins. Der Ordner muss **neben** `ExoImageViewer` liegen und `exocommon` heißen.

Nach dem ersten Bauen zeigt `git status` vielleicht `Cargo.lock` als geändert an: Dann ist `exocommon` neuer als die dort eingetragene Version. Das schadet nicht. Sollte ein neueres `exocommon` einmal nicht passen, nehmen Sie die Version, mit der GitHub baut; sie steht in [build.yml](../../.github/workflows/build.yml) hinter `checkout --quiet`:

```bash
git -C ../exocommon checkout 8f16b05
```

## 3. Bauen und starten

```bash
export QMAKE=/usr/bin/qmake6
cargo build
target/debug/exoimageviewer docs/guide/pictures
```

Unter Ubuntu:

```bash
export QMAKE=/usr/bin/qmake6 TURBOJPEG_SOURCE=vendor
cargo build --features bundled-jpeg
target/debug/exoimageviewer docs/guide/pictures
```

`QMAKE` sagt, welches Qt gemeint ist. Ist nur Qt 6 installiert, wird es auch ohne diese Angabe gefunden.

Das erste Bauen dauert einige Minuten, weil auch alle verwendeten Bibliotheken übersetzt werden. Nach einer Änderung wird nur noch das Programm selbst gebaut.

Starten Sie die Datei in `target/debug` selbst, nicht `cargo run`: Unter Linux besteht das Programm aus einem kleinen Starter und einer Bibliothek daneben, und `cargo run` allein legt die Bibliothek nicht dorthin.

## 4. Testen

```bash
cargo build --workspace --bins
cargo test --workspace
```

(Ubuntu: beide mit `--features bundled-jpeg`.) Die erste Zeile ist nötig, weil die Tests die Erweiterungen starten. Kein Test braucht das Internet oder einen Bildschirm. Am Ende darf nirgends `FAILED` stehen; die wenigen mit `ignored` brauchen etwas, das es nicht überall gibt. Mehr über die Tests: [Testen](de.md#testen).

## 5. Das fertige Programm

```bash
cargo build --release
bash tools/pack-linux.sh
dist/linux/exoimageviewer/exoimageviewer
```

(Ubuntu: `cargo build --release --features bundled-jpeg`.)

Danach liegt in `dist/linux`:

- `exoimageviewer/`: das Programm mit seinen Erweiterungen und Skins, startbereit. Der Ordner lässt sich an jeden Ort verschieben.
- `exoimageviewer-VERSION-linux-x86_64.tar.gz`: dasselbe, gepackt.

Das Paket läuft auf Systemen mit gleichem oder neuerem glibc und Qt als dort, wo es gebaut wurde. Darum entstehen die Pakete auf GitHub unter Debian 13. Der letzte Schritt dieses Baus braucht etwa 9 GB Arbeitsspeicher: Schließen Sie vorher andere große Programme.

## Das Programm für Windows

Auch das entsteht unter Linux, die Pakete auf GitHub ebenso. Unter Ubuntu 26.04, nach den Schritten oben:

```bash
sudo apt-get install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
bash tools/pack-windows.sh
```

Hier ist `--features bundled-jpeg` nicht nötig: Für Windows wird libjpeg-turbo immer eingebaut. In `dist/windows` liegen danach `exoimageviewer.exe` mit den Ordnern `plugins` und `skins` und dasselbe als `.zip`. Die `.exe` braucht nichts außer Windows selbst, auch kein Qt.

**Unter Windows selbst hat es noch niemand gebaut.** Wenn es Ihnen gelingt, [schreiben Sie uns, wie](https://github.com/JoeSz/ExoImageViewer/issues). Das Programm ist nicht signiert, darum fragt Windows vor dem ersten Start nach, und mit eingeschaltetem Smart App Control startet es gar nicht.

## macOS

Das Programm für macOS baut GitHub; auf einem frischen Mac ist diese Schritte noch niemand durchgegangen. Dort geschieht Folgendes, wenn [Rust](https://rustup.rs) und [Homebrew](https://brew.sh) da sind:

```bash
brew install nasm
cargo build --release
bash tools/make-mac-app.sh arm64 out
```

(Auf einem Intel-Mac `x86_64` statt `arm64`.) Qt ist nicht nötig.

## Die Beispiel-Erweiterungen

In [plugins](../../plugins) liegen zwei kleine für den Anfang, je eine einzige Quelldatei. Beide können dasselbe: das Negativ des ausgewählten Teils, Größe und Ort der Datei als Text und eine Aktion, die nur Zeit braucht. Die eine ist ein Programm, die andere eine Bibliothek. Das Programm ist auch im fertigen Viewer dabei: **Einstellungen → Erweiterungen → Beispiel-Erweiterung**, ausgeschaltet, bis Sie es einschalten.

**Das Programm**, im Ordner des Projekts (`cargo build` ohne `-p` baut es mit):

```bash
cargo build --release -p example-program
```

Die fertige Datei ist `target/release/example-program`.

**Die Bibliothek**, ohne cargo:

```bash
cd plugins/example-library
rustc --edition 2021 -O --crate-type cdylib -o example-library.so main.rs
```

So probieren Sie aus, was Sie geändert haben: im Viewer **Einstellungen → Erweiterungen → Ordner öffnen**, dort einen Ordner mit dem Namen der Erweiterung anlegen und die fertige Datei zusammen mit ihrer `plugin.toml` hineinlegen. Was hier liegt, geht dem vor, was mit dem Programm kam. Dann **Erneut prüfen** und einschalten. Wie Sie eine eigene schreiben: [Eine erste Erweiterung](de.md#eine-erste-erweiterung) und [Eine Erweiterung schreiben](../plugins.de.md).

## Wie lange, wie viel Platz

Gemessen auf einem Laptop mit 16 Threads und 16 GB Arbeitsspeicher:

| | Ubuntu 26.04 | Fedora 44 | Arch |
|---|---|---|---|
| Pakete, geladen / installiert | 455 MB / 2,1 GB | 485 MB / 2,0 GB | 394 MB / 1,8 GB |
| Rust und die Bibliotheken von crates.io | 2,9 GB | 2,9 GB | 2,8 GB |
| `cargo build`, das erste Mal | 3 ½ Min., 10 GB | 3 ½ Min., 10 GB | 4 Min., 10 GB |
| Tests, samt Bauen | 6 Min., 31 GB | 6 Min., 31 GB | 7 Min., 31 GB |
| `cargo build --release` | 7 ½ Min., 3 GB | 7 Min., 3 GB | 8 Min., 3 GB |
| Das Programm für Windows | 11 ½ Min., 3 GB | | |

Die Gigabytes der Builds liegen im Ordner `target`. `cargo clean` löscht ihn.

## Übliche Fehler

| Das steht da | Das bedeutet es, und das hilft |
|---|---|
| `` failed to load manifest for dependency `exocommon` `` | Der Ordner `exocommon` liegt nicht neben `ExoImageViewer` oder heißt anders. Siehe [Der Quellcode](#2-der-quellcode). |
| `Package 'libturbojpeg' has version '2.1.5', required version is '>= 3.0'` | Das libjpeg-turbo des Systems ist zu alt, wie unter Ubuntu. Bauen Sie mit `TURBOJPEG_SOURCE=vendor` und `--features bundled-jpeg`. |
| `` Trying to build turbojpeg from source, but the `cmake` feature is disabled `` | Nur der erste der beiden Zusätze war da: `--features bundled-jpeg` fehlt. |
| `"c++" … "cpp_closures.cpp" … exit status: 1` | Qt 6 oder seine Header-Dateien wurden nicht gefunden. Installieren Sie die Pakete Ihres Systems von oben und setzen Sie `QMAKE=/usr/bin/qmake6`. Danach einmal `cargo clean`: Sonst bleibt, was ohne Qt übersetzt wurde. |
| `pack-skins.sh: bsdtar: command not found` | Weder `zip` noch `bsdtar` ist installiert. Installieren Sie `zip` und starten Sie `tools/pack-linux.sh` noch einmal; neu gebaut werden muss nichts. |
| `` called `Result::unwrap()` on an `Err` value: NoFont `` | Nur bei den Tests: Das System hat keine Schrift. Installieren Sie eine, zum Beispiel DejaVu. |

Etwas anderes? [Schreiben Sie uns](https://github.com/JoeSz/ExoImageViewer/issues), mit dem System und den letzten dreißig Zeilen.
