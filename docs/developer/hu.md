# ExoImageViewer: fejlesztőknek

Nyelvek: [English](en.md) · Magyar · [Deutsch](de.md)

Hogyan épül fel a program, hogyan fordítható, futtatható és tesztelhető, és hogyan bővíthető: bővítménnyel, skinnel, új nyelvvel vagy magának a programnak a módosításával.
Hogy mit tud a felhasználóinak, az a [használati útmutatóban](../guide/hu.md) van.

| Azt szeretném … | Itt van leírva |
|---|---|
| … hogy új funkciója legyen, a program módosítása nélkül | [Az első bővítmény](#az-első-bővítmény), aztán [Bővítmény írása](../plugins.hu.md) |
| … hogy más színei és ikonjai legyenek | [Skin készítése](../skins.hu.md) (programozás nélkül) |
| … lefordítani a saját nyelvemre | [Szövegek és nyelvek](#szövegek-és-nyelvek) |
| … lefordítani a forráskódot vagy módosítani a programot | [Fordítás](#fordítás) és ami utána jön |
| … hibát jelenteni | [Hibák és javaslatok](#hibák-és-javaslatok) |

## A részei

A program Rustban készült, az ablakai [Slintben](https://slint.dev). Nincs benne böngésző és szemétgyűjtő sem; a gombokat és a listákat Linuxon a Qt, Windowson és macOS-en maga a Slint rajzolja.

```mermaid
flowchart LR
    ui["ui/*.slint<br>az ablakok"] <--> app["src/app.rs, src/app/<br>összeköti az ablakot és a munkát"]
    app --> work["src/<br>a munka, ablakok nélkül"]
    work --> core["crates/exoimage-core<br>képfájlok, adatok, bővítménykezelő"]
    work <-->|JSON-sorok és<br>közös memória| plugins["plugins/<br>önálló programok"]
    browser["ExoImageBrowser"] --> core
```

| Mappa | Mi van benne |
|---|---|
| `ui/` | az ablakok; a `main.slint` a főablak, a `tr.slint`-ben a Rustból használt szövegek vannak |
| `src/app.rs`, `src/app/` | mi történik, ha rákattintanak valamire: ablakonként vagy panelenként egy fájl |
| `src/` | maga a munka, témánként egy fájl: `prefetch.rs` előtöltés, `edit/` egy kép módosítása, `batch/` sok kép, `screenshot/`, `print.rs`, `settings.rs` … Minden fájl első sorai megmondják, mire való. |
| `crates/exoimage-core/` | közös az [ExoImageBrowserrel](https://github.com/JoeSz/ExoImageBrowser): képfájlok olvasása és írása (`image_io/`), fájltípusok, kis képek, a bővítmények keresése és futtatása (`plugins/`), az Ollama beállítása (`setup/`) |
| `crates/layered/` | a Photoshop, a Krita, az OpenRaster és a GIMP fájljait olvassa; az utóbbinál ő rakja egymásra a rétegeket (`blend.rs`) |
| `plugins/` | a programmal jövő bővítmények és két példa |
| `../exocommon/` | a projekt mellett: az összes Exo program beállítás-ablaka és skinjei ([exocommon](https://github.com/JoeSz/exocommon)) |
| `lang/` | a fordítások |
| `docs/` | a használati útmutató (a programba is belefordul), ezek az oldalak, a bővítmények és skinek leírása |
| `tools/` | a csomagokat készítő szkriptek |

A `src/main.rs` és a `src/starter.rs` csak az a kis fájl, amire rákattintanak. Linuxon ez futás közben tölti be magát a programot (`exoimageviewer.app`, egy könyvtár), így akkor is tud szólni, ha hiányzik a Qt.

### Hogyan kerül egy kép a képernyőre

1. A `src/folder.rs` tudja, milyen képek vannak a mappában, és milyen sorrendben.
2. A `src/prefetch.rs` néhány szála beolvassa a képet és a szomszédait. A beállításokban megadott határig a memóriában maradnak, ezért a következő kép azonnal ott van.
3. A `crates/exoimage-core/src/image_io/load.rs` az első bájtjairól ismeri fel a fájlt, nem a nevéről, és kicsomagolja. A különleges formátumoknak saját fájljuk van mellette (`heic.rs`, `jxl.rs`, `layers.rs`, `svg.rs`). A színprofil nem írja át a képpontokat, mellettük marad (`LoadedImage::colours`), és csak rajzoláskor számít (`colour.rs`, `src/app/colours.rs`).
4. A `src/view/` a látható részt rajzolja ki a szükséges méretben. Kisebb másolatok előre készülnek, ezért gyors a nagyítás.

**Az ablak szálán semmi lassú nem fut.** A munka külön szálra megy, az eredménye pedig a `slint::invoke_from_event_loop` hívással jön vissza; a `src/app.rs` `in_thread` függvénye mindkettőt elintézi.

### Hogyan ment egy képet

Az új fájl először a régi mellé íródik ki, és csak utána, egy lépésben kerül a helyére (`write_atomic` az `image_io/save.rs` fájlban). Ha valami nem sikerül, a régi fájl megvan. A módosításokat lépések listájaként őrzi (`src/edit/`), ezért mindegyik visszavonható, a csak elforgatott vagy megvágott JPEG-fájlokat pedig kicsomagolás nélkül alakítja át.

## Fordítás

Friss, stabil Rust kell hozzá ([rustup](https://rustup.rs)). Linuxon Qt 6 is a fejlécfájljaival, egy C++-fordító, clang, cmake és libjpeg-turbo.

Arch Linux:

```bash
sudo pacman -S --needed rustup base-devel clang cmake pkgconf qt6-base qt6-svg qt6-wayland libjpeg-turbo
rustup default stable
git clone https://github.com/JoeSz/exocommon.git
git clone https://github.com/JoeSz/ExoImageViewer.git
cd ExoImageViewer
QMAKE=/usr/bin/qmake6 cargo build
target/debug/exoimageviewer kep.jpg
```

Az `exocommon` az összes Exo program közös beállítás-ablaka; a projekt mappája mellett kell lennie.

(Linuxon a `cargo run` önmagában nem teszi a program könyvtárát az indító mellé.)

Debian 13, Windows és macOS: minden lépés a [.github/workflows/build.yml](../../.github/workflows/build.yml) fájlban van, az összes csomag nevével. Ha a rendszerben nincs libjpeg-turbo 3, így fordítsd: `TURBOJPEG_SOURCE=vendor` és `--features bundled-jpeg`. A windowsos program Linuxon is lefordul: `--target x86_64-pc-windows-gnu`.

A bővítmények a programmal együtt fordulnak. Fejlesztés közben külön programokként a `target/debug` mappában vannak; a program mindegyiket maga mellett, a `plugins/NÉV` mappában keresi, a `plugin.toml` fájljával együtt. Így kerül a legegyszerűbben minden a helyére:

```bash
QMAKE=/usr/bin/qmake6 cargo build --release
tools/pack-linux.sh          # dist/linux/exoimageviewer/ : a program a bővítményeivel és a skinjeivel, futásra készen, és a .tar.gz
```

## Tesztelés

```bash
cargo build --workspace --bins                              # a tesztek elindítják a bővítményeket
cargo test --workspace                                      # minden teszt
cargo test --lib sealed                                     # csak azok, amelyeknek a nevében ez a szó van
cargo clippy --workspace --all-targets -- -D warnings       # semmit nem írhat ki
cargo fmt
```

- A tesztek annak a fájlnak a végén vannak, amelyikhez tartoznak. A képeiket futás közben rajzolják (`crates/exoimage-core/src/test_fixtures.rs`), ezért nincs képfájl a projektben, és nem is marad utánuk semmi.
- Egyik teszthez sem kell internet vagy igazi modell. A szervereket utánozzák.
- Az `ignored` jelű tesztekhez olyasmi kell, ami nincs meg mindenhol, például egy asztal; az ok ott áll mellettük.

Próbálgatáshoz hasznosak:

| Változó | Mit csinál |
|---|---|
| `EXOIMAGEVIEWER_TIMING=1` | kiírja a terminálba, mi mennyi ideig tart |
| `EXOIMAGEVIEWER_SETTINGS=FÁJL` | a sajátod helyett ezek a beállítások; a bővítményeket és a skineket is e mellett a fájl mellett keresi |
| `EXOIMAGEVIEWER_MPV=FÁJL` | a videólejátszó tesztjei ezt a libmpv-t használják |
| `EXOIMAGEVIEWER_MODELS=MAPPA` | ezzel a tesztek az `image-ai` igazi AI-modelljeit is futtatják, ha megvannak |

## Az első bővítmény

Bővítmény bármilyen nyelven írható. Ez Pythonban van, Linuxra és macOS-re, és szövegként kiírja a kép méretét.

1. **Beállítások → Bővítmények → Mappa megnyitása.** Készíts ott egy `picture-size` nevű mappát.
2. Tegyél bele egy `plugin.toml` fájlt:

   ```toml
   api = 2
   type = "program"
   name = "Picture size"
   names = { hu = "Képméret" }
   version = "1.0.0"
   file = "picture-size"

   [[action]]
   id = "size"
   label = "Size of the picture"
   labels = { hu = "A kép mérete" }
   output = "text"
   ```

3. Mellé pedig a programot, `picture-size` néven:

   ```python
   #!/usr/bin/env python3
   import json, sys

   def say(**message):
       print(json.dumps(message), flush=True)

   for line in sys.stdin:
       message = json.loads(line)
       if message["type"] == "run":
           million = message["width"] * message["height"] / 1_000_000
           say(type="text", text=f"{message['width']} x {message['height']}, {million:.1f} megapixels")
           say(type="done")
   ```

4. **Újraellenőrzés**, kapcsold be, majd **Eszközök → Bővítmények → A kép mérete**.

![Az új bővítmény válaszolt](pictures/plugin-hu.webp)

Egy bővítmény módosíthatja is a képet, megkaphatja csak a kijelölt részt vagy azt, amit a felhasználó befestett, letölthet modelleket, vagy egészen új fájlfajtákat nyithat meg. Mindez az összes üzenettel és mindegyik fajtához példával a **[Bővítmény írása](../plugins.hu.md)** oldalon van. Kiindulásnak jók a [plugins/example-program](../../plugins/example-program) és a [plugins/example-library](../../plugins/example-library) mappák.

![A bővítmények oldala](../guide/pictures/plugins-hu.webp)

A program saját bővítményei is ugyanígy működnek:

| Bővítmény | Mit csinál | Mit lehet belőle megtanulni |
|---|---|---|
| `image-ai` | nagyítás, eltüntetés, szöveg kiolvasása | modellek, folyamatjelzés, videókártya vagy processzor |
| `ai-assistant` | leírások egy nyelvi modellel | a szöveg darabjai, ahogy íródik |
| `ai-image-edit` | rajzol a befestett részre | beszélgetés egy szerverrel |
| `cloud-services` | internetes modellek | az egyetlen rész, ami oda mehet |
| `secret-files` | titkosítás és rejtés | csak a programnak szóló eredmények (`data`) |
| `video-player` | videók | folyamatosan futó és rajzoló program |
| `pdf-djvu`, `text-documents` | dokumentumok | fájlok oldalanként, a `document-host` segítségével |
| `layered-pictures` | képek | a Photoshop, a Krita, az OpenRaster és a GIMP fájljai, a `crates/layered` segítségével |

## Skinek

A skin egy mappa vagy zip fájl színekkel és, ha akarod, ikonokkal. Nincs benne program, ezért nem kell hozzá programozni tudni. A **[Skin készítése](../skins.hu.md)** oldalon minden szín és minden ikon neve ott van. Ugyanaz a skin az ExoImageBrowserben és az ExoMotionben is működik.

![A skinek oldala](pictures/appearance-hu.webp)

## Szövegek és nyelvek

A programban a szöveg angol: `@tr("Rotate left")` a `.slint` fájlokban, a Rustból jövő szövegekhez pedig az `ui/tr.slint` függvényei. A fordítások a `lang/NYELV/LC_MESSAGES/exoimageviewer.po` fájlokban vannak, és a programba fordulnak bele. A [Poedit](https://poedit.net) vagy bármelyik szövegszerkesztő megnyitja őket.

**Egy szöveg javítása:** az angol alatti `msgstr` sort kell átírni.

**Új nyelv**, például a francia:

1. Másold a `lang/de` mappát `lang/fr` néven, és fordítsd le a `msgstr` sorokat. Ami hiányzik, az angolul marad.
2. Vedd fel a nyelvet az `ui/settings_window.slint` listájába, a kódját pedig a `src/app.rs` fájlba oda, ahol a `"hu"` és a `"de"` áll (három helyen).
3. A használati útmutató: másold a `docs/guide/en.md` fájlt `fr.md` néven, fordítsd le, és vedd fel a `src/guide.rs` `LANGUAGES` listájába. Ez később is ráér.
4. A bővítmények maguk mondják meg a nevüket: `names` és `labels` mindegyik `plugin.toml` fájlban.

A rövid szavak a legjobbak: egy gomb magyarul vagy németül könnyen kétszer olyan hosszú, mint angolul, ezért nézd végig egyszer az ablakokat a saját nyelveden.

## A program módosítása

- **Egy téma, egy fájl.** A munka nem tud az ablakokról (`src/`), az ablakok nem dolgoznak (`src/app/`, `ui/`). Így a legtöbb dolog ablak nélkül is tesztelhető.
- **A főablak egy új funkciójának** általában négy része van: a menüpont az `ui/main.slint` fájlban, egy visszahívás, a függvény a `src/app/` mappában, és a fordítások.
- **A megjegyzés azt mondja el, miért,** angolul és egyszerű szavakkal. Hogy mit, azt a kód mondja el.
- **Nincs új függőség szükség nélkül.** A `Cargo.toml` minden soránál ott áll, mire való.
- **Az emberek képei náluk maradnak.** Semmi nem megy az internetre, hacsak a felhasználó meg nem nyomott hozzá egy gombot, és ami titkosított, soha nem kerül titkosítatlanul a lemezre. Ezen nem változtatunk.
- Az útmutató módosítása után a `target/debug/exoimageviewer --write-guide docs/guide` készíti el újra a weboldalait.

## Kiadások

A verzió a `Cargo.toml` fájlban van. Az ugyanilyen számú címke (`v0.46.0`) indítja el a GitHubon az építést: tesztek, aztán a csomagok Linuxra, Windowsra és macOS-re, a végén pedig a kiadás az ellenőrzőösszegekkel. A fájlok neve nem változhat, mert a program **Van újabb verzió?** gombja ezeket keresi.

## Hibák és javaslatok

Írj a [hibajegyek](https://github.com/JoeSz/ExoImageViewer/issues) közé: mit csináltál, mit vártál, és mi történt helyette. A **Súgó → Az ExoImageViewer névjegye** kiírja a verziót, a **Beállítások → Állapot** oldalon pedig van egy gomb, ami kimásolja, mit talált a program a rendszereden. Ha egy bizonyos fájllal van baj, az segít a legtöbbet, ha megkapjuk; előbb nézd meg, nincs-e benne valami magánjellegű (az **Eszközök → A fájl bájtjai** megmutatja, mi van benne).

Nagyobb módosítás előtt kérdezz rá ott, mielőtt munkát fektetnél bele. A licenc GPL-3.0-or-later; amit beküldesz, ugyanez alá kerül.
