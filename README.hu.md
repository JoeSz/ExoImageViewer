# ExoImageViewer

[English](README.md)

![A főablak](docs/guide/pictures/main-hu.webp)

| Kép javítása | Rajzolás a képre | Sok kép egyszerre |
|---|---|---|
| ![Kép javítása](docs/guide/pictures/adjust-hu.webp) | ![Rajzolás a képre](docs/guide/pictures/draw-hu.webp) | ![Sok kép egyszerre](docs/guide/pictures/batch-hu.webp) |

Gyors képnézegető (Rust + Slint) Linuxra, Windowsra és macOS-re: zoom, kijelölés, vágás,
mentés, fájlműveletek, többmonitoros képernyőkép; az iPhone-ok HEIC-fotóit is megnyitja. A 2016-os JSImageViewer utódja.

**Használati útmutató:** [English](docs/guide/en.md) · [Magyar](docs/guide/hu.md) · [Deutsch](docs/guide/de.md)

Fejlesztés alatt, de használható.

## Letöltés

A [kiadások oldalán](https://github.com/JoeSz/ExoImageViewer/releases/latest) rendszerenként:

| Rendszer | Fájl |
|---|---|
| Windows 10 / 11 | `exoimageviewer-VERZIÓ-windows-x86_64.exe` |
| Linux, a rendszer Qt 6-jával | `exoimageviewer-VERZIÓ-linux-x86_64.tar.gz` |
| Linux, minden egy fájlban | `exoimageviewer-VERZIÓ-linux-x86_64.AppImage` |
| macOS (Apple / Intel) | `exoimageviewer-VERZIÓ-macos-arm64.zip` / `…-x86_64.zip` |

Linuxon csomagold ki a `.tar.gz`-t, és az `exoimageviewer`-t indítsd; az `exoimageviewer.app` maradjon mellette. Az AppImage-et
előbb futtathatóvá kell tenni (`chmod +x FÁJL`). A Linux-fájlokhoz glibc 2.41 vagy újabb kell. Ha a Qt 6 hiányzik, a
program egy ablakban megmondja, mit kell telepíteni. A Mac- és a Windows-fájl nincs aláírva: a rendszer az első
indításkor rákérdezhet, vagy (Windows Smart App Control) le is tilthatja. A Mac-változatot még senki nem próbálta ki.

## Receptek a parancssorból

A kötegelt ablakban mentett beállítások név szerint futtathatók; a mellette megadott kapcsolók felülírják a receptet:

```
exoimageviewer --no-gui --batch-recipe "Webre 1920" ~/Képek/nyaralás
```

## Fordítás

Arch alapú rendszeren:

```bash
sudo pacman -S --needed rustup base-devel clang cmake pkgconf qt6-base qt6-svg qt6-wayland libjpeg-turbo
rustup default stable
QMAKE=/usr/bin/qmake6 cargo build --release
tools/pack-linux.sh          # dist/linux/exoimageviewer/ (két fájl) és a .tar.gz
```

Fejlesztés közben: `cargo build`, majd `target/debug/exoimageviewer` (Linuxon a `cargo run` önmagában nem teszi a
programkönyvtárat az indító mellé).

Debian, Windows, macOS és az AppImage: `.github/workflows/build.yml`.

## Felépítés

- `ui/*.slint`: a felület leírása; `ui/tr.slint`: a Rust oldali, fordítandó szövegek.
- `src/`: a program (`lib.rs` indulás, `app.rs` a felület bekötése, `settings.rs` beállítások; `main.rs` és `starter.rs`: a kattintható fájl).
- `lang/<nyelv>/LC_MESSAGES/exoimageviewer.po`: fordítások (magyar, német); a programba fordítódnak.
- `ui/icons/papirus/`: Papirus ikonok, `ui/icons/own/`: saját ikonok.
- Beállítások: a program mellett, `exoimageviewer-settings-linux.toml` (kilépéskor íródik); írásvédett mappánál
  `~/.config/exoimageviewer/settings.toml`. Próbához máshová: `EXOIMAGEVIEWER_SETTINGS=/út/fájl.toml`.

## Útmutató és új verziók

- A szöveg a `docs/guide/{en,hu,de}.md` fájlokban van, a képek a `docs/guide/pictures/` mappában. Mind a programba fordul
  (Súgó → Használati útmutató, F1). A weboldalak ebből készülnek: `exoimageviewer --write-guide docs/guide`; egy teszt
  szól, ha elmaradt. A GitHub az `.md` fájlokat magától megjeleníti; a `docs/` mappából a GitHub Pages is
  ki tudja tenni a HTML-t (`docs/.nojekyll`).
- Kiadás: `version` a `Cargo.toml`-ban, commit, majd ugyanaz címkeként: `git tag v0.2.1 && git push origin main v0.2.1`.
  A GitHub lefordítja mindhárom rendszerre, lefuttatja a teszteket, és elkészíti a kiadást (`SHA256SUMS.txt`-vel).
  Ha bármelyik rendszeren hiba van, nem készül kiadás.

## Licenc

GPL-3.0-or-later (`LICENSE`). A Papirus ikonok GPL-3.0 alatt állnak (`ui/icons/papirus/LICENSE`).
