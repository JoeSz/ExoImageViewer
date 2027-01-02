# Az ExoImageViewer fordítása

Nyelvek: [English](building.en.md) · Magyar · [Deutsch](building.de.md)

Az üres rendszertől a kész programig: mit kell telepíteni, milyen parancsok kellenek, mennyi ideig tart, és mit jelentenek a szokásos hibák. Minden linuxos parancs pontosan így futott le egy frissen telepített rendszeren, a 0.50.0 verzióval, 2027 januárjában. Hogy a kódban mi hol van: [A forráskód](code.hu.md).

- [Röviden](#röviden)
- [1. Csomagok](#1-csomagok): [Ubuntu 26.04](#ubuntu-2604) · [Fedora 44](#fedora-44) · [Arch Linux](#arch-linux)
- [2. A forráskód letöltése](#2-a-forráskód-letöltése)
- [3. Fordítás és indítás](#3-fordítás-és-indítás)
- [4. Tesztek](#4-tesztek)
- [5. A kész program](#5-a-kész-program)
- [A windowsos program](#a-windowsos-program)
- [macOS](#macos)
- [A példabővítmények](#a-példabővítmények)
- [Mennyi idő, mennyi hely](#mennyi-idő-mennyi-hely)
- [Szokásos hibák](#szokásos-hibák)

## Röviden

1. Telepítsd a rendszered csomagjait és a Rustot.
2. Tölts le két mappát a GitHubról **egymás mellé**: `exocommon` és `ExoImageViewer`.
3. `cargo build`, aztán `target/debug/exoimageviewer kep.jpg`.

Az első próbához 15 GB szabad hely kell, a tesztekkel együtt 40 GB.

## 1. Csomagok

### Ubuntu 26.04

```bash
sudo apt-get update
sudo apt-get install git curl build-essential clang cmake nasm pkg-config zip qt6-base-dev qt6-base-private-dev qt6-svg-dev qt6-svg-plugins qt6-wayland libfontconfig-dev libwayland-dev libxkbcommon-dev
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
. "$HOME/.cargo/env"
```

Az Ubuntuban libjpeg-turbo 2.1 van, a programnak 3.0 kell. Ezért itt a programba fordul bele, és ezen az oldalon **minden** `cargo` parancshoz két kiegészítés kell. Az első abban a terminálban érvényes, amelyikbe beírod:

```bash
export TURBOJPEG_SOURCE=vendor
```

A második a `--features bundled-jpeg` a `cargo build` és a `cargo test` után. Ugyanígy megy minden más rendszeren is, amelyikben nincs libjpeg-turbo 3.

### Fedora 44

```bash
sudo dnf install git gcc-c++ clang cmake nasm pkgconf-pkg-config zip qt6-qtbase-devel qt6-qtbase-private-devel qt6-qtsvg-devel qt6-qtwayland turbojpeg-devel fontconfig-devel wayland-devel libxkbcommon-devel
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
. "$HOME/.cargo/env"
```

### Arch Linux

A Garudához, az EndeavourOS-hez, a CachyOS-hez és a többi, erre épülő rendszerhez is.

```bash
sudo pacman -Syu --needed git rustup base-devel clang cmake pkgconf qt6-base qt6-svg qt6-wayland libjpeg-turbo
rustup default stable
```

Egy asztali környezet nélküli rendszerben egyetlen betűtípus sincs, és ilyenkor a szöveget rajzoló tesztek megbuknak. Ehhez elég a `sudo pacman -S ttf-dejavu`.

## 2. A forráskód letöltése

```bash
git clone https://github.com/JoeSz/exocommon.git
git clone https://github.com/JoeSz/ExoImageViewer.git
cd ExoImageViewer
```

Az [exocommon](https://github.com/JoeSz/exocommon) az a rész, ami az összes Exo programban közös: a beállítások ablaka, a menük, a skinek. Az `ExoImageViewer` mappa **mellett** kell lennie, és `exocommon` legyen a neve.

Az első fordítás után a `git status` módosítottnak mutathatja a `Cargo.lock` fájlt: ilyenkor az `exocommon` újabb, mint az ott feljegyzett verzió. Ez nem baj. Ha egyszer egy újabb `exocommon` mégsem illene hozzá, vedd azt a verziót, amelyikkel a GitHub fordít; a [build.yml](../../.github/workflows/build.yml) fájlban a `checkout --quiet` után áll:

```bash
git -C ../exocommon checkout 8f16b05
```

## 3. Fordítás és indítás

```bash
export QMAKE=/usr/bin/qmake6
cargo build
target/debug/exoimageviewer docs/guide/pictures
```

Ubuntun:

```bash
export QMAKE=/usr/bin/qmake6 TURBOJPEG_SOURCE=vendor
cargo build --features bundled-jpeg
target/debug/exoimageviewer docs/guide/pictures
```

A `QMAKE` mondja meg, melyik Qt kell. Ha csak Qt 6 van telepítve, nélküle is megtalálja.

Az első fordítás néhány perc, mert az összes felhasznált könyvtár is lefordul. Egy módosítás után már csak maga a program fordul újra.

A `target/debug` mappában lévő fájlt indítsd, ne a `cargo run` parancsot: Linuxon a program egy kis indítóból és egy mellette lévő könyvtárból áll, és a `cargo run` önmagában nem teszi oda a könyvtárat.

## 4. Tesztek

```bash
cargo build --workspace --bins
cargo test --workspace
```

(Ubuntun mindkettő `--features bundled-jpeg` kiegészítéssel.) Az első sor azért kell, mert a tesztek elindítják a bővítményeket. Egyik teszthez sem kell internet vagy képernyő. A végén sehol sem állhat `FAILED`; annak a néhánynak, amelyik `ignored`, olyasmi kell, ami nincs meg mindenhol. Több a tesztekről: [Tesztelés](hu.md#tesztelés).

## 5. A kész program

```bash
cargo build --release
bash tools/pack-linux.sh
dist/linux/exoimageviewer/exoimageviewer
```

(Ubuntun: `cargo build --release --features bundled-jpeg`.)

Ezután ez van a `dist/linux` mappában:

- `exoimageviewer/`: a program a bővítményeivel és a skinjeivel, futásra készen. A mappa bárhová áthelyezhető.
- `exoimageviewer-VERZIÓ-linux-x86_64.tar.gz`: ugyanez becsomagolva.

A csomag olyan rendszereken fut, amelyeken ugyanolyan vagy újabb a glibc és a Qt, mint ahol készült. Ezért készülnek a GitHubon lévő csomagok Debian 13-on. Ennek a fordításnak az utolsó lépéséhez nagyjából 9 GB memória kell: előtte zárd be a többi nagy programot.

## A windowsos program

Ez is Linuxon készül, a GitHubon lévő csomagok is így. Ubuntu 26.04 alatt, a fenti lépések után:

```bash
sudo apt-get install gcc-mingw-w64-x86-64 g++-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
bash tools/pack-windows.sh
```

Ide nem kell a `--features bundled-jpeg`: Windowsra a libjpeg-turbo mindig belefordul. A `dist/windows` mappában utána ott az `exoimageviewer.exe` a `plugins` és a `skins` mappával, és ugyanez `.zip` fájlként. Az `.exe` fájlnak a Windowson kívül semmi sem kell, Qt sem.

**Magán a Windowson még senki sem próbálta lefordítani.** Ha neked sikerül, [írd meg, hogyan](https://github.com/JoeSz/ExoImageViewer/issues). A program nincs aláírva, ezért a Windows az első indítás előtt rákérdez, bekapcsolt Smart App Control mellett pedig el sem indítja.

## macOS

A macOS-es programot a GitHub fordítja; friss Macen ezeket a lépéseket még senki sem járta végig. Ott ez történik, miután megvan a [Rust](https://rustup.rs) és a [Homebrew](https://brew.sh):

```bash
brew install nasm
cargo build --release
bash tools/make-mac-app.sh arm64 out
```

(Inteles Macen `arm64` helyett `x86_64`.) Qt nem kell hozzá.

## A példabővítmények

A [plugins](../../plugins) mappában van két kicsi, amelyikből el lehet indulni, mindkettő egyetlen forrásfájl. Ugyanazt tudják: a kijelölt rész negatívját, a fájl méretét és helyét szövegként, és van egy művelet, ami csak az időt húzza. Az egyik program, a másik könyvtár. A program a kész nézegetőben is benne van: **Beállítások → Bővítmények → Példabővítmény**, kikapcsolva, amíg be nem kapcsolod.

**A program**, a projekt mappájában (a `cargo build` `-p` nélkül is elkészíti):

```bash
cargo build --release -p example-program
```

A kész fájl a `target/release/example-program`.

**A könyvtár**, cargo nélkül:

```bash
cd plugins/example-library
rustc --edition 2021 -O --crate-type cdylib -o example-library.so main.rs
```

Így próbálhatod ki, amit módosítottál: a nézegetőben **Beállítások → Bővítmények → Mappa megnyitása**, ott készíts egy mappát a bővítmény nevével, és tedd bele a kész fájlt a `plugin.toml` fájljával együtt. Ami itt van, az megelőzi a programmal jött változatot. Utána **Újraellenőrzés**, és kapcsold be. Hogyan írhatsz sajátot: [Az első bővítmény](hu.md#az-első-bővítmény) és [Bővítmény írása](../plugins.hu.md).

## Mennyi idő, mennyi hely

Egy 16 szálas, 16 GB memóriás laptopon mérve:

| | Ubuntu 26.04 | Fedora 44 | Arch |
|---|---|---|---|
| Csomagok, letöltve / telepítve | 455 MB / 2,1 GB | 485 MB / 2,0 GB | 394 MB / 1,8 GB |
| A Rust és a crates.io könyvtárai | 2,9 GB | 2,9 GB | 2,8 GB |
| `cargo build`, először | 3 és fél perc, 10 GB | 3 és fél perc, 10 GB | 4 perc, 10 GB |
| Tesztek, a fordításukkal együtt | 6 perc, 31 GB | 6 perc, 31 GB | 7 perc, 31 GB |
| `cargo build --release` | 7 és fél perc, 3 GB | 7 perc, 3 GB | 8 perc, 3 GB |
| A windowsos program | 11 és fél perc, 3 GB | | |

A fordítások gigabájtjai a `target` mappában vannak. A `cargo clean` törli.

## Szokásos hibák

| Ezt írja ki | Ezt jelenti, és ez segít |
|---|---|
| `` failed to load manifest for dependency `exocommon` `` | Az `exocommon` mappa nem az `ExoImageViewer` mellett van, vagy más a neve. Lásd: [A forráskód letöltése](#2-a-forráskód-letöltése). |
| `Package 'libturbojpeg' has version '2.1.5', required version is '>= 3.0'` | A rendszer libjpeg-turbo csomagja túl régi, mint az Ubuntuban. Fordítsd így: `TURBOJPEG_SOURCE=vendor` és `--features bundled-jpeg`. |
| `` Trying to build turbojpeg from source, but the `cmake` feature is disabled `` | A két kiegészítésből csak az első volt ott: hiányzik a `--features bundled-jpeg`. |
| `"c++" … "cpp_closures.cpp" … exit status: 1` | Nem találta a Qt 6-ot vagy a fejlécfájljait. Telepítsd a rendszered fenti csomagjait, és add meg: `QMAKE=/usr/bin/qmake6`. Utána egyszer `cargo clean`, különben megtartja, amit Qt nélkül fordított. |
| `pack-skins.sh: bsdtar: command not found` | Se `zip`, se `bsdtar` nincs telepítve. Telepítsd a `zip` csomagot, és futtasd újra a `tools/pack-linux.sh` szkriptet; újrafordítani semmit sem kell. |
| `` called `Result::unwrap()` on an `Err` value: NoFont `` | Csak a teszteknél: a rendszerben nincs betűtípus. Telepíts egyet, például a DejaVut. |

Valami más a baj? [Írd meg nekünk](https://github.com/JoeSz/ExoImageViewer/issues) a rendszer nevével és az utolsó harminc sorral.
