# Az ExoImageViewer forráskódja

Nyelvek: [English](code.en.md) · Magyar · [Deutsch](code.de.md)

Annak, aki először látja ezt a kódot: mi hol van, mi történik az indítástól addig, hogy a kép megjelenik a képernyőn, mi kihez tartozik, és hol érdemes elkezdeni egy módosítást. Hogyan kell lefordítani: [Fordítás](building.hu.md). A rövid áttekintés, a bővítmények, a skinek és a nyelvek: [Fejlesztőknek](hu.md).

- [A térkép](#a-térkép)
- [Az indítástól a képig](#az-indítástól-a-képig)
- [Mi kihez tartozik](#mi-kihez-tartozik)
- [A szálak](#a-szálak)
- [Hogyan működik egy kép módosítása](#hogyan-működik-egy-kép-módosítása)
- [Hogyan fut egy bővítmény](#hogyan-fut-egy-bővítmény)
- [Hol kezdd](#hol-kezdd)
- [Az összes fájl](#az-összes-fájl)

Minden forrásfájl néhány sorral kezdődik, amely megmondja, mire való. Ha ez az oldal és egy fájl ellentmond egymásnak, a fájlnak van igaza. (Az olyan szavak ezekben a sorokban, mint a "round 3, task 30", egy régi munkalista sorszámai, más jelentésük nincs.)

## A térkép

Négy réteg van. Mindegyik csak az alatta lévőket ismeri.

| Réteg | Hol | Mit csinál |
|---|---|---|
| Ablakok | `ui/*.slint` | amit látni: menük, gombok, mezők. Nem dönt semmiről. |
| Összekötés | `src/app.rs`, `src/app/` | mi történik egy kattintásra vagy billentyűre; ez tölti meg az ablakokat |
| Munka | `src/` | minden, ami ablak nélkül is elvégezhető, és ezért ablak nélkül tesztelhető is |
| Fájlok | `crates/exoimage-core/` | képfájlok olvasása és írása, bővítmények futtatása; közös az ExoImageBrowserrel |

Mellettük vannak a bővítmények (`plugins/`), amelyek önálló programok, és a `../exocommon` mappa: ebben van az összes Exo program beállítás-ablaka, menüi, skinjei, valamint a beállítások és adatok helyének kezelése.

Négy fájlt érdemes először elolvasni, ebben a sorrendben:

1. `src/lib.rs`: a parancssor, és hogy mit kezd vele a program
2. `src/app.rs` eleje, a `run` függvényig: a program állapota és az ablak indulása
3. `src/prefetch.rs`: a képek előtöltése
4. `src/view/render.rs`: a kirajzolásuk

## Az indítástól a képig

**1. A fájl, amire kattintanak.** A `src/main.rs` egészen kicsi. Windowson és macOS-en rögtön az `exoimageviewer_app::main()` függvényt hívja. Linuxon ez az *indító* (`src/starter.rs`): futás közben tölti be a tulajdonképpeni programot, egy mellette lévő könyvtárat, és meghívja annak `exoimageviewer_main` függvényét. Ha hiányzik a Qt, ez nem sikerül, de az indító akkor is tud nyitni egy kis ablakot, amely megmondja, milyen csomagok kellenek.

**2. A parancssor.** A `src/lib.rs` `main()` függvénye olvassa. Az ablak nélküli munka (`--batch`, `--no-gui`, `--series` ...) itt rögtön megtörténik, és a program véget ér. Egyébként:

- A `Settings::load()` beolvassa a beállításokat.
- A `single_instance::claim` megnézi, fut-e már a program, ha csak egy példány futhat. Ha igen, az kapja meg a fájl nevét, ez pedig kilép.
- A `storage::begin()` megkeresi a beállítások és az adatok mappáját, és odaköltözteti a régebbieket.
- Az `app::run(...)` megnyitja az ablakot, és akkor tér vissza, amikor bezárták.

**3. Az ablak.** A `src/app.rs` `run` függvénye létrehozza a `MainWindow`-t, a helyére teszi az `AppState`-et, elindítja a betöltő szálakat, minden gombot összeköt a függvényével (`connect_callbacks`), és az `open_path` függvénnyel megnyitja a fájlt. Ezután az eseményhurok fut a program végéig; a legvégén mentődnek a beállítások.

**4. A mappa.** Az `open_path` egy `FolderList`-et készít (`src/folder.rs`): a mappa összes képe a maga sorrendjében, és hogy melyik az aktuális.

**5. A kép kérése.** A `show_path` a lényeg: minden út, amely egy másik képhez vezet, ide fut be. A dokumentumok a `src/app/pdf.rs`-be, a videók a `src/app/video.rs`-be mennek tovább. Képnél megmondja a `Prefetcher`-nek, mi kell most: először ez a kép, aztán mindkét irányban kettő. Ha a kép már a memóriában van, azonnal látszik. Ha nincs, a régi marad a képernyőn, amíg az új el nem készül.

**6. A betöltés.** A `Prefetcher` egyik szála meghívja a `load_image` függvényt (`crates/exoimage-core/src/image_io/load.rs`). Ez a fájl első bájtjaiból állapítja meg, mi az, kicsomagolja, és úgy fordítja, ahogy a fényképezőgép feljegyezte. Az eredményből a `MipChain::build` kisebb másolatokat készít, mindegyik feleakkora, mint az előző. A kettő együtt egy `Prepared`.

**7. Vissza az ablakhoz.** A szál az eseményhurkon keresztül hívja a `handle_prefetch_events` függvényt. Ha a felhasználó még mindig erre a képre vár, a `display` veszi át: új `ViewState`, nincs módosítás, nincs kijelölés, az ablak felveszi a megfelelő méretet, `redraw`.

**8. A rajzolás.** A `redraw` pontosan annyi képpontból álló puffert készít, amennyi a vászonra fér. A `render_view` (`src/view/render.rs`) a legjobban illő másolatból kiveszi a látható részt, és a megfelelő méretre hozza. Közben a színek a kép profiljából a monitoréba kerülnek át (`src/app/colours.rs`). Ami éppen nyitva van, ráteszi a magáét: effektusok, a rajz, egy lap sarkai. A kész puffert a Slint képként kapja meg (`set_canvas_image`), és csak megmutatja.

Az `EXOIMAGEVIEWER_TIMING=1` a legtöbb lépés idejét kiírja a terminálba.

## Mi kihez tartozik

| Típus | Fájl | Mi ez |
|---|---|---|
| `AppState` | `src/app.rs` | minden, amit a főablak tud. Pontosan egy van belőle, az ablak szálán; a `with_state(\|st\| ...)` adja kölcsön. |
| `Settings` | `src/settings.rs` | ami a beállításfájlban van. Az `AppState`-hez tartozik. A program végén íródik ki; néhány ablak azonnal kiírja. |
| `FolderList` | `src/folder.rs` | a mappa fájljai, a sorrendjük és az aktuális |
| `Prefetcher` | `src/prefetch.rs` | a betöltő szálak és a memóriában lévő képek. Ő dönti el, mit dob ki, ha betelt a nekik szánt memória. |
| `LoadedImage` | `image_io/load.rs` | egy kép, ahogy a fájljából kijött: képpontok, formátum, tájolás, színprofil |
| `MipChain` | `src/view/render.rs` | a kisebb másolatai a rajzoláshoz |
| `Prepared` | `src/prefetch.rs` | a kettő együtt. `Arc` tartja, így a gyorsítótár és a képernyő ugyanazt használja. |
| `ViewState` | `src/view/state.rs` | nagyítás és hely: a képernyő pontjait a kép pontjaira számolja át és vissza |
| `Selection`, `Shape` | `src/view/` | a kijelölt rész, a kép képpontjaiban |
| `EditState` | `src/app.rs` | csak akkor van, ha a képet módosították: egy `History` és a módosított kép `MipChain`-je |
| `History`, `EditOp` | `src/edit/` | a módosítások listája. Az eredeti mindig megmarad. |
| `UnsavedGuard` | `src/edit/mod.rs` | megjegyzi, mit akart a felhasználó, amíg a mentetlen módosításokról szóló kérdés nyitva van |
| `Plugin`, `Job`, `Answer` | `exoimage-core/src/plugins/` | egy megtalált bővítmény, egy neki szóló feladat, és ami visszajött |
| `Platform` | `src/platform.rs` | ami rendszerenként más: lomtár, képernyőkép, más programok indítása |

Három szabály tartozik hozzá:

- **`with_state`-en belül soha ne hívj `with_state`-et.** Az állapot egy `RefCell`-ben van, és a program hibával leállna. Az a függvény, amelynek olyankor kell az állapot, amikor már valakinél van, `st: &mut AppState` formában kapja meg.
- **Csak az ablak szála nyúlhat az ablakhoz és az állapothoz.** A többi szál odaküldi az eredményét.
- **A helyek a kép képpontjaiban vannak megadva**, nem a képernyőéiben, ahol csak valaminek meg kell maradnia (kijelölés, rajz, módosítások). Képernyőbeli hely csak a rajzoláshoz lesz belőlük.

A legtöbb panel az `AppState` egyik mezőjében tartja a magáét, és a mező neve a fájljáé: `draw`, `straighten`, `clear`, `tone`, `compare`, `pdf`, `video`. A `None` azt jelenti, hogy a panel zárva van. A többi ablak (sok kép, animáció, bájtok, titkosítás) a saját fájljában tartja az állapotát.

## A szálak

Az ablak szálának soha nem szabad várnia. Mellette fut minden, ami egy pillanatnál tovább tarthat.

| Ki | Fájl | Mire |
|---|---|---|
| betöltés, 2 szál | `src/prefetch.rs` | az egyik annak a képnek, amelyre a felhasználó vár, a másik a szomszédoknak |
| `work` | `in_thread` a `src/app.rs`-ben | egyetlen dolog, amely után valami megváltozik az ablakban. Ez a szokásos mód. |
| `save` | `src/app.rs` | mentés; a program megvárja, mielőtt kilép |
| kis képek | `src/thumbs.rs` | csak azok, amelyek a csíkban látszanak, és néhány mellettük |
| `batch-1`, `-2` ... | `src/batch/run.rs` | sok kép |
| `pdf` | `src/pdf/worker.rs` | dokumentumok oldalai; amit utoljára kértek, az jön először |
| egy animáció képkockái | `src/app/player.rs` | néhány kockával előre |
| rajzok | `src/app/vector.rs` | SVG élesen, az aktuális nagyításban |
| `file-watch` | `src/app/editors.rs` | észreveszi, ha egy másik program módosította a fájlt |
| `single-instance` | `src/single_instance.rs` | a későbbi indításoktól érkező fájlnevekre vár |
| `shortcut` | `src/hotkey.rs` | billentyűkre vár, amíg másik program van elöl |
| futó bővítményenként egy | `exoimage-core/src/plugins/mod.rs` | azt olvassa, amit a bővítmény mond |

Az eredmények a `slint::invoke_from_event_loop` segítségével jönnek vissza. Az `in_thread(ui, work, then)` mindezt elvégzi: a `work` az ablak mellett fut, a `then` megkapja az ablakot és az eredményt.

```rust
in_thread(
    ui,
    move || read_something_slow(&path),             // another thread: no window, no state here
    |ui, result| ui.set_info_text(result.into()),   // the thread of the window again
);
```

Mire a `then` lefut, a felhasználó talán már egy másik képnél jár. Ezért előbb hasonlítsd össze, hogy az eredmény még ahhoz tartozik-e, ami a képernyőn van.

Az összes képponton végigmenő ciklusok soronként oszlanak el a processzor magjai között (`par_rows` a `crates/exoimage-core/src/pixels.rs`-ben).

## Hogyan működik egy kép módosítása

Példának a balra forgatás:

1. A menüpont, a gomb és a billentyű a `ui/main.slint`-ben mind az `edit-op` callbacket hívja, a `"rotate-left"` névvel.
2. A `src/app.rs` `connect_callbacks` függvénye a névből `EditOp::Rotate270`-et csinál, és átadja az `edit(ui, |history| history.push(...))` függvénynek.
3. Az `edit` létrehoz egy `EditState`-et, ha még nincs, hozzáteszi a lépést, újra elkészíti a kisebb másolatokat, és rajzol.
4. A képpontokon az `apply` dolgozik a `src/edit/ops.rs`-ben: a régi kép be, az új kép ki.

**A visszavonás** leveszi az utolsó lépést a listáról, és a többit újra lejátssza az eredetitől. Így nem kell minden lépéshez egy másolat a képről.

**A mentés** (`save` a `src/app.rs`-ben) megnézi, hogy egy JPEG-et csak forgattak, tükröztek vagy vágtak-e. Ha igen, a `src/image_io/jpeg_lossless.rs` kicsomagolás nélkül rendezi át a blokkjait. Minden más az `image_io/save.rs`-en megy át: becsomagolás a memóriában, a fényképezőgép adatainak visszatétele, kiírás a fájl mellé, majd egyetlen lépésben a régi helyére.

**Mielőtt valami elveszne**, minden kiút a `guarded(ui, AfterAsk::...)` függvényen megy át. Ha van mentetlen módosítás, előbb kérdez, és a válasz után teszi meg, amit a felhasználó akart.

## Hogyan fut egy bővítmény

1. Induláskor az `exoimage-core/src/plugins/` megkeresi azokat a mappákat, amelyekben `plugin.toml` van; hogy hol, azt a `src/plugins.rs` mondja meg.
2. A `src/app/plugins.rs` menüpontokat készít a műveleteikből.
3. Egy kattintásból `Job` lesz: melyik művelet, a kép vagy egy része, a beállítások értékei.
4. Ha a bővítmény önálló program, a kép olyan memóriába kerül, amelyet mindketten látnak (`shared_memory.rs`). A feladatok és a válaszok egy-egy JSON-sorként mennek a bemenetén és a kimenetén (`messages.rs`). A könyvtár típusú bővítményt a program közvetlenül hívja.
5. Az `Answer` egy kép, egy szöveg vagy semmi. A képből a módosítások listájának egy lépése lesz, mint bármely más módosításból.

Ha egy programként futó bővítmény összeomlik, a nézegető fut tovább. A `keep_running` jelű bővítmény a munkája után még egy ideig megmarad, hogy egy nagy modellt ne kelljen minden alkalommal betölteni.

A dokumentumok, a videók és a réteges képek ugyanilyen bővítményeket használnak, de a maguk módján beszélnek velük: `src/documents.rs`, `src/video.rs`, `src/layers.rs`.

## Hol kezdd

| Azt szeretném … | Itt kezdd |
|---|---|
| … **új képmódosítást** hozzáadni | egy új `EditOp` a `src/edit/ops.rs`-ben, a munkája az `apply`-ban; utána a menüpont és a callback a `ui/main.slint`-ben, és a függvény a `src/app.rs`-ben, a forgatás mintájára |
| … **új lépést a sok képhez** | `StepKind` a `src/batch/steps.rs`-ben, a mezői a `ui/batch_steps.slint`-ben, a parancssori neve a `src/batch/cli.rs`-ben |
| … **új fájlfajtát** olvasni | a programon belül: `FileFormat` és `load.rs` az `image_io/` mappában, egy saját fájl a `heic.rs` mellett, és a végződések a `filetypes.rs`-ben. A program módosítása nélkül: egy bővítmény `[pictures]` vagy `[document]` résszel ([Bővítmény írása](../plugins.hu.md)) |
| … **új beállítást** | a mező a szokásos értékével a `src/settings.rs`-ben, a sora a `src/app/options.rs`-ben, a szövege a `ui/settings_text.slint`-ben |
| … **új gombot az eszköztárra** | a neve az `ALL` listában a `src/toolbar.rs`-ben, az ikonja és a szövege a `ui/toolbar.slint`-ben, a működése a `ui/main.slint`-ben |
| … **új billentyűt** | `key-pressed` a `ui/main.slint`-ben, és a billentyűk listája a használati útmutatóban |
| … **új panelt a vászon alá** | másolni a legkisebbet, a `src/app/redeye.rs`-t érdemes; a `src/app/panels.rs`-nek is tudnia kell róla |
| … **másképp rajzolni** valamit | `redraw` a `src/app.rs`-ben, aztán `src/view/render.rs` |
| … valamit **csak az egyik rendszeren** módosítani | `src/platform.rs`, `src/screen.rs`, `src/screenshot/` |
| … a **beállítás-ablakot, a menüket vagy a skineket** módosítani | ezek az [exocommonban](https://github.com/JoeSz/exocommon) vannak, és az összes Exo programban megváltoznak |

Így találod meg annak a kódját, amit a képernyőn látsz: keresd meg az angol szövegét az `ui/` mappában. Mellette áll egy callback neve, például `open-rename`. Rustban ugyanez `on_open_rename` néven szerepel.

## Az összes fájl

### `src/`: a program

| Fájl | Mi van benne |
|---|---|
| `main.rs` | a fájl, amelyet elindítanak |
| `starter.rs`, `starter/window.rs` | Linux: betölti a programot, és segít, ha valami hiányzik; az ablaka az asztali környezet könyvtárai nélkül rajzolódik |
| `lib.rs` | a parancssor, az ablak nélküli munka, az indulás sorrendje |
| `app.rs` | az állapot, a főablak, megnyitás, lapozás, nagyítás, egér és billentyűk, mentés |
| `settings.rs`, `storage.rs` | a beállításfájl; a beállítások és az adatok mappái |
| `folder.rs`, `tree.rs`, `thumbs.rs` | egy mappa képei; a mappafa; a kis képek |
| `prefetch.rs`, `memory.rs` | előtöltés; mennyi a szabad memória |
| `info.rs`, `map.rs`, `described.rs` | a tulajdonságpanel adatai; a kis térkép; amit a photo-describe szkript tud egy képről |
| `fileops.rs`, `clipboard.rs`, `wallpaper.rs` | másolás, áthelyezés, átnevezés; vágólap; háttérkép |
| `print.rs` | hová kerül a kép a papíron, PDF belőle, a rendszer nyomtatóablaka |
| `animation.rs` | animációk készítése és módosítása |
| `pdf.rs`, `pdf/layout.rs`, `pdf/worker.rs` | dokumentumok: hogyan kérdezi őket a program, hol vannak az oldalak, a rajzoló szál |
| `documents.rs`, `video.rs`, `layers.rs` | a dokumentumok, videók és réteges képek bővítményeivel folytatott beszélgetés |
| `hex.rs`, `hex_edit.rs` | egy fájl bájtjai és a módosításuk |
| `sealed.rs` | titkosított képek: csak a memóriába fejti vissza őket |
| `plugins.rs`, `downloads.rs`, `models.rs`, `shared_models.rs` | hol vannak a bővítmények; letöltött bővítmények és modellek; a közös modellmappa |
| `assistant.rs`, `image_editor.rs`, `model_program.rs`, `comfy_setup.rs` | nyelvi modellek és rajzoló modellek: mit választottak, a programjaik indítása és beállítása |
| `platform.rs`, `screen.rs`, `portal.rs`, `theme.rs` | ami rendszerenként más: lomtár és programok, a képernyő szabad része, a Linux párbeszédablakai, világos és sötét |
| `single_instance.rs`, `hotkey.rs`, `integrate.rs`, `packages.rs`, `update.rs` | csak egy futó program; bárhonnan működő billentyűk; startmenü; hogyan telepíthető egy csomag; újabb verziók |
| `toolbar.rs`, `own_buttons.rs`, `image_browser.rs` | az eszköztár; a felhasználó gombjai; a böngészőprogram |
| `guide.rs`, `outline.rs` | a használati útmutató weblapként; maszkból körvonal |

### `src/app/`: ablakonként vagy panelenként egy fájl

| Fájl | Mit köt össze |
|---|---|
| `menu.rs`, `toolbar.rs`, `bars.rs`, `panels.rs`, `status.rs` | menük, eszköztár, "csak a kép", a panelek nyitása és zárása, az Állapot oldal |
| `strip.rs`, `tree.rs`, `details.rs`, `notes.rs`, `described.rs` | a csík, a mappafa és a tulajdonságpanel kártyái |
| `colours.rs`, `place.rs`, `dialogs.rs`, `tray.rs`, `skins.rs` | a monitor színei, az ablakok mérete és helye, párbeszédablakok, az óra melletti ikon, skinek |
| `tone.rs`, `effects.rs`, `develop.rs`, `redeye.rs`, `clear.rs`, `straighten.rs`, `draw.rs` | a képet módosító eszközök |
| `lens.rs`, `compare.rs`, `player.rs`, `vector.rs`, `subject.rs` | nagyító, két kép, animációk, rajzok, a téma kijelölése |
| `pdf.rs`, `video.rs`, `document_ai.rs` | dokumentumok, videók, kérdések egy dokumentumról |
| `batch_window.rs`, `animation_window.rs`, `print_window.rs`, `hex_window.rs`, `secret.rs` | a sok kép, az animációk, a nyomtatás, a bájtok, valamint a titkosítás és elrejtés ablaka |
| `sealed.rs`, `editors.rs` | a jelszó kérdése; más programok a fájlhoz |
| `series.rs`, `standby.rs` | képernyőképek sorozatban és billentyűre |
| `plugins.rs`, `models.rs`, `assistant.rs`, `image_editor.rs`, `ollama.rs`, `cloud.rs` | bővítmények, a modelljeik és minden, ami AI |
| `options.rs`, `about.rs` | a beállítás-ablak; a névjegy |

### `src/edit/`, `src/view/`, `src/batch/`, `src/screenshot/`

| Fájl | Mi van benne |
|---|---|
| `edit/ops.rs`, `edit/history.rs`, `edit/mod.rs` | a lépések, a listájuk, a kérdés, mielőtt elvesznének |
| `edit/tone.rs`, `adjust.rs`, `enhance.rs`, `filters.rs`, `effect.rs`, `redeye.rs` | fényerő és színek, a kép javítása, szürke és szépia, elmosás és élesítés, vörös szem |
| `edit/document.rs` | egy lefényképezett lap kiegyenesítése |
| `edit/board.rs`, `drawing.rs`, `bubble.rs`, `fill.rs`, `picture.rs`, `overlay.rs`, `marks.rs` | rajzolás: egér, elemek, szövegbuborék, kitöltés, rátett képek, szöveg, az ecset |
| `view/state.rs`, `render.rs`, `selection.rs`, `shape.rs`, `differences.rs` | nagyítás és hely, rajzolás, a kijelölés és az alakja, miben tér el két kép |
| `batch/run.rs`, `ops.rs`, `steps.rs`, `naming.rs`, `list.rs`, `place.rs`, `cli.rs` | a futás, a munka egy fájlon, a lépései, az új nevek, a lista, hogy egy fájl ne számítson kettőnek, a parancssor |
| `screenshot/mod.rs`, `series.rs` | melyik módot választja; számozott képek sorban |
| `screenshot/kwin.rs`, `kscreen.rs`, `spectacle.rs`, `other.rs`, `windows.rs`, `macos.rs`, `area.rs`, `area_window.rs` | az egyes rendszerek módjai; terület kiválasztása Windowson |
| `image_io/jpeg_lossless.rs` | JPEG-fájlok veszteségmentes forgatása és vágása |

### `crates/`: közös más programokkal

| Fájl | Mi van benne |
|---|---|
| `exoimage-core/src/image_io/load.rs`, `save.rs` | egy kép olvasása és írása |
| `image_io/heic.rs`, `jxl.rs`, `svg.rs`, `layers.rs`, `anim.rs`, `anim_write.rs` és `raw.rs` | a formátumok, amelyeknek saját útjuk van |
| `image_io/metadata.rs`, `details.rs`, `exif_fields.rs`, `exif_write.rs`, `meta_edit.rs`, `resolution.rs` | a fényképezőgép adatai: megtartás, megjelenítés, módosítás, törlés |
| `image_io/notes.rs`, `xmp.rs`, `iptc.rs` | cím, leírás, címkék és értékelés |
| `image_io/opened.rs` | egy fájlt a lemezről olvas-e, vagy, ha titkosított volt, a memóriából |
| `colour.rs`, `filetypes.rs`, `fonts.rs`, `small.rs`, `pixels.rs`, `memory.rs` | színprofilok, fájltípusok, betűtípusok, kis képek, segédfüggvények |
| `plugins/mod.rs`, `messages.rs`, `models.rs`, `shared_memory.rs` | bővítmények keresése és futtatása, az üzeneteik, a modelljeik, a közös memória |
| `setup/` | az Ollama letöltése és indítása |
| `test_fixtures.rs` | képek, amelyeket a tesztek maguknak rajzolnak |
| `layered/` | Photoshop (`psd.rs`), Krita és OpenRaster (`zipped.rs`), GIMP (`gimp.rs`, `blend.rs`) |

### `plugins/`

Minden mappában van egy `plugin.toml`, amely megmondja, mit tud a bővítmény, és egy `main.rs` a beszélgetéssel. Hogy melyik mit csinál: [Fejlesztőknek](hu.md#az-első-bővítmény). Három dolog nem magától értetődő:

- A `document-host` nem bővítmény, hanem a `pdf-djvu` és a `text-documents` közös része.
- A `cloud-services` az `ai-assistant` és az `ai-image-edit` forrásaiból fordul. Csak az a két fájl a sajátja, amelynek a nevében `limits` van; ezek mondják meg, hová csatlakozhat egy bővítmény. Így az ehhez a géphez készült bővítményekben egyetlen internetcím sincs.
- Az `example-program` és az `example-library` ugyanazt csinálja a két lehetséges módon.

### `ui/`

A `main.slint` a főablak, és messze a legnagyobb fájl: menük, eszköztár, vászon, billentyűk. A `tr.slint`-ben a Rustból használt szövegek és a színek vannak. A `settings_window.slint`-ben csak az van, amit a nézegető hozzátesz a közös beállítás-ablakhoz. Minden más fájl egy ablak, panel vagy kártya, és ugyanaz a neve, mint a `src/app/` mappában lévő párjának, ha van neki; az első sorai megmondják.

### A többi

| Hol | Mi |
|---|---|
| `build.rs` | Rust-kódot készít az `ui/` mappából, befordítja a nyelveket, lefordítja a Qt-hoz tartozó néhány sor C++-t, Windowson hozzáteszi az exe ikonját és leírását (`build_windows.rs`, a bővítményekhez is) |
| `lang/` | a fordítások |
| `tools/` | a program csomagolása az egyes rendszerekre |
| `tests/fixtures/` | a KDE válaszai a tesztekhez (monitorok elrendezése) |
| `.github/workflows/build.yml` | tesztek és csomagok minden rendszerre |
