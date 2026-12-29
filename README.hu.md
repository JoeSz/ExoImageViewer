# ExoImageViewer

[English](README.md)

![A főablak, fele világos, fele sötét](docs/pictures/main-hu.webp)

Gyors képnézegető Linuxra, Windowsra és macOS-re. Megnyitod a fotót, végiglapozod a mappát, vágsz, javítasz, rajzolsz rá,
átalakítod: mindezt egy programban, telepítés nélkül. A 2016-os JSImageViewer utódja.

- **Gyors.** Rustban készült, nincs benne böngésző. A következő képeket előre betölti, így lapozáskor nem kell várni. [Megmértük](#mennyire-gyors)
- **Testre szabható.** Te választod ki az eszköztár gombjait és a sorrendjüket, a világos vagy sötét kinézetet, a görgő szerepét és a látható sávokat. Vagy elrejtesz mindent a képen kívül.
- **Sok formátumot ismer.** JPEG, PNG, WebP, GIF, APNG, TIFF, az iPhone HEIC-fotói, AVIF, JPEG XL, SVG, Photoshop (PSD), PDF, DjVu, RAW fotók és mások; Word, Excel, e-könyvek és szövegek egy gombbal letölthető bővítménnyel; videók a rendszer mpv lejátszójával.
- **Több rendszeren fut.** Ugyanaz a program Linuxon, Windowson és macOS-en, a rendszer kinézetével. Magyarul, németül és angolul.
- **Szabad és nyílt forrású.** GPL-3.0, nincs reklám, nincs fiók, nincs adatgyűjtés. A hálózatot csak akkor használja, ha olyan gombot nyomsz meg, amihez kell.

**Használati útmutató:** [English](docs/guide/en.md) · [Magyar](docs/guide/hu.md) · [Deutsch](docs/guide/de.md)

| Kép javítása | Rajzolás a képre | Sok kép egyszerre |
|---|---|---|
| ![Kép javítása](docs/pictures/adjust-hu.webp) | ![Rajzolás a képre](docs/pictures/draw-hu.webp) | ![Sok kép egyszerre](docs/pictures/batch-hu.webp) |

| Mást rajzol a befestett részre, a saját gépeden futó modellel | Tizenhat skin |
|---|---|
| ![Mást rajzol a befestett részre, a saját gépeden futó modellel](docs/pictures/change-hu.webp) | ![Tizenhat skin](docs/pictures/skins-hu.webp) |

## Mennyire gyors?

![A mért idők](docs/pictures/speed-hu.svg)

| 24 megapixeles fotók | Idő |
|---|---|
| a program indításától addig, amíg a fotó ott van | 195 ms (183-207, öt indítás) |
| a következő, már betöltött fotó | 8 ms (6-17, tizenegy fotó) |

A 0.13-as verzióval mértük, egy laptop (Core 7 240H) virtuális Linuxán; a képernyő frissítése ehhez még hozzájön. A saját gépeden az
`EXOIMAGEVIEWER_TIMING=1 exoimageviewer foto.jpg` írja ki az időket.

## Mit tud?

**Nézegetés**

- Következő és előző kép a nyilakkal, a PageUp és PageDown billentyűvel, az egérgörgővel vagy a képsávra kattintva
- Mappafa a bal oldalon, felül a kedvenc mappáiddal
- Képsáv az ablak alján; a szélét húzva nagyobbak lesznek a képek
- Ablakhoz igazítás, szélességhez igazítás, valódi méret, 100-900% az 1-9 billentyűkkel, nagyító az egérnél
- Teljes képernyő, vagy csak a kép, sávok nélkül
- A képeket előre betölti, az általad megadott memóriakereten belül
- Animációk (GIF, APNG, WebP): megállítás, léptetés kockánként, vagy a csúszkával bármelyik kockára
- PDF és DjVu oldalanként, a szövegük is kiolvasható
- Word, Excel, PowerPoint, OpenDocument, EPUB, HTML és szövegfájlok (9 MB-os bővítmény, kérésre töltődik le)
- Cím, leírás és címkék egy fotóhoz a saját nyelvi modelleddel (Ollama, LM Studio, Lemonade; az Ollamát modellel együtt egy gomb beállítja); dokumentumok összefoglalása, kérdés a szövegükről, adatok táblázatba gyűjtése, képernyőképek magyarázata
- Nagyítás 2×-re és 4×-re, a háttér, a tárgyak és a zaj eltüntetése, a kép tárgyának kijelölése, szöveg kiolvasása AI-val, a saját gépeden (a modelleket kérésre tölti le)
- Mást rajzol a kép befestett részére egy modellel, ami ComfyUI-ban (ezt a program be is állítja neked), Lemonade-ban, stable-diffusion.cpp-ben, Automatic1111-ben vagy Forge-ban fut
- Videók (mpv kell hozzá): lapozás közben az egész videó hang nélkül gyorsan végigpörög, lejátszás hangsáv- és feliratválasztással, és bármelyik képkocka képként
- Oldalsáv: hisztogram, fényképezőgép, expozíció, hely a térképen, leírás, címkék és értékelés
- Két kép összehasonlítása, az eltérések pirossal jelölve
- A fájl bájtjai (HEX), a részei színezve; át is írhatók
- Fájlok és mappák titkosítása jelszóval (age formátumban), vagy elrejtésük képekbe; a titkosított képek úgy nézhetők és szerkeszthetők, mint a többi, visszafejtve csak a memóriában vannak

**Szerkesztés**

- Vágás, átméretezés, forgatás, tükrözés, kiegyenesítés; a JPEG forgatása és vágása minőségromlás nélkül
- Fény, kontraszt, színek, szintek, görbék, vagy javítás egy kattintással
- Nyilak, vonalak, keretek, szöveg, szövegbuborékok, számok és más képek rárajzolása; végleges kitakarás tömör sávval
- Bármely program saját gombként az eszköztárra tehető
- Más színek és ikonok skinekkel; tizenhat a programmal jön, és sajátot programozás nélkül is készíthetsz ([docs/skins.md](docs/skins.md), angolul)
- Szűrők, vízjel, vörösszem-javítás, lefotózott dokumentum optimalizálása (egyenes, sima, fehér), RAW előhívása
- Animáció készítése képekből, vagy meglévő módosítása
- Leírás, címkék és értékelés beírása a fájlba

**Sok kép egyszerre**

- Átméretezés, átalakítás, javítás, forgatás, vízjel, átnevezés és a hely eltávolítása egy menetben
- A lépések receptként menthetők és újra futtathatók, parancssorból is

**Képernyőkép**

- Az összes monitor egyszerre, valódi képpontokban, egy monitor, egy ablak, egy terület vagy egy rögzített téglalap
- Készenlét az óra mellett: minden billentyűnyomás ment egy képet, vagy magától készít egyet néhány másodpercenként

**Fájlok és rendszer**

- Másolás vagy áthelyezés tíz kedvenc mappába egy billentyűvel, átnevezés, kukába dobás
- Megnyitás más programmal, nyomtatás előnézettel, beállítás háttérképnek
- Bármelyik mappából fut. Kérésre beírja magát a start menübe és a „Megnyitás ezzel” listába
- Kérésre frissíti magát

## Letöltés

A [kiadások oldalán](https://github.com/JoeSz/ExoImageViewer/releases/latest) rendszerenként:

| Rendszer | Fájl |
|---|---|
| Windows 10 / 11 | `exoimageviewer-VERZIÓ-windows-x86_64.zip` |
| Linux, a rendszer Qt 6-jával | `exoimageviewer-VERZIÓ-linux-x86_64.tar.gz` |
| Linux, minden egy fájlban | `exoimageviewer-VERZIÓ-linux-x86_64.AppImage` |
| macOS (Apple / Intel) | `exoimageviewer-VERZIÓ-macos-arm64.zip` / `…-x86_64.zip` |

Windowson csomagold ki a `.zip`-et, és az `exoimageviewer.exe`-t indítsd; a külön letölthető `.exe` ugyanaz a program a bővítmények (videó, AI) nélkül.
Linuxon csomagold ki a `.tar.gz`-t, és az `exoimageviewer`-t indítsd; az `exoimageviewer.app` és a `plugins` mappa maradjon mellette. Az AppImage-et
előbb futtathatóvá kell tenni (`chmod +x FÁJL`). A Linux-fájlokhoz glibc 2.41 vagy újabb kell. Ha a Qt 6 hiányzik, a
program egy ablakban megmondja, mit kell telepíteni. A Mac- és a Windows-fájl nincs aláírva: a rendszer az első
indításkor rákérdezhet, vagy (Windows Smart App Control) le is tilthatja. A Mac-változatot még senki nem próbálta ki.

### Bővítmények

A bővítmény külön program, ezért minden rendszeren más fájl. Ezzel nem kell foglalkoznod: minden fenti letöltésben a saját rendszeréhez valók
vannak, a többit a program tölti le.

| Bővítmény | Honnan jön |
|---|---|
| Videólejátszó, AI-képjavító, AI-asszisztens, AI-képszerkesztő, felhős szolgáltatások (OpenAI kulccsal, a ChatGPT-csomagod), titkosítás és rejtés, PDF és DjVu | benne van minden letöltésben, csak az egyetlen `.exe`-ben nincs |
| Szöveges dokumentumok (Word, Excel, PowerPoint, e-könyv …) | **Beállítások → Bővítmények → Letöltés**. A kiadás oldalán lévő `text-documents-RENDSZER.zip` fájlok ehhez a gombhoz valók, kézzel nem kell letöltened őket |
| Mások bővítményei | a saját rendszeredhez való, kicsomagolva abba a mappába, amit a **Beállítások → Bővítmények → Mappa megnyitása** mutat |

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
tools/pack-linux.sh          # dist/linux/exoimageviewer/ (a program) és a .tar.gz
```

Fejlesztés közben: `cargo build`, majd `target/debug/exoimageviewer` (Linuxon a `cargo run` önmagában nem teszi a
programkönyvtárat az indító mellé).

Debian, Windows, macOS és az AppImage: `.github/workflows/build.yml`.

## Felépítés

- `ui/*.slint`: a felület leírása; `ui/tr.slint`: a Rust oldali, fordítandó szövegek.
- `src/`: a program (`lib.rs` indulás, `app.rs` a felület bekötése, `settings.rs` beállítások; `main.rs` és `starter.rs`: a kattintható fájl).
- `lang/<nyelv>/LC_MESSAGES/exoimageviewer.po`: fordítások (magyar, német); a programba fordítódnak.
- `plugins/`: a videólejátszó (`plugins/video-player`) az AI-képjavító (`plugins/image-ai`), az AI-asszisztens (`plugins/ai-assistant`), az AI-képszerkesztő (`plugins/ai-image-edit`), a felhős szolgáltatások (`plugins/cloud-services`; más rész nem tud képet küldeni az internetre) és a titkosító (`plugins/secret-files`), mind a programmal együtt fordul, a külön letölthető (`plugins/text-documents`), és két példa.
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

GPL-3.0-or-later (`LICENSE`). A Papirus ikonok GPL-3.0 alatt állnak (`ui/icons/papirus/LICENSE`). A szövegkiolvasó magyar szótövei (`plugins/image-ai/hungarian.words`) a Magyar Ispellből valók (Németh László és Godó Ferenc), MPL 2.0 vagy LGPL 3+ alatt.
