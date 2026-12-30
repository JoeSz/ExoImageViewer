# Skin készítése

[English](skins.md) · Magyar · [Deutsch](skins.de.md)

A skin a program színeit és ikonjait változtatja meg. Egy mappa, benne egy `skin.toml` fájllal és, ha akarod, egy `icons` mappával. Nincs benne
program, csak színek és képek. Az ExoImageViewer, az ExoImageBrowser és az ExoMotion ugyanazt a formátumot olvassa, így egy skin mindháromban működik.

![Négy a tizenhét skinből](guide/pictures/skins-hu.webp)

A program ezeket a mappákat a beállításfájlja melletti `skins` mappában (**Beállítások → Megjelenés → Mappa megnyitása**) és a program melletti `skins` mappában keresi. Ha
mindkettőben van ugyanolyan nevű mappa, a beállításfájl melletti számít. A skin a **Beállítások → Megjelenés** oldalon választható ki.

```
skins/
  midnight/
    skin.toml
    icons/
      document-open.svg
      zoom-in.svg
```

### Vagy egyetlen zip fájl

A `skins/midnight.zip` ugyanúgy működik, mint a `skins/midnight` mappa: tedd a `skin.toml` fájlt és az `icons` mappát egy zipbe, és add tovább azt az egy fájlt. Senkinek nem
kell kicsomagolnia, a program így olvassa, és semmit nem ír a lemezre. A fájlok lehetnek a zip legfelső szintjén vagy mind egy mappában.
Ha van mellette ugyanolyan nevű mappa, az számít. Amíg tehát készítesz vagy módosítasz egy skint, dolgozz a mappában.
Egy zip legfeljebb 64 MB lehet, és nem lehet rajta jelszó.

## skin.toml

```toml
api = 1
name = "Midnight"
names = { hu = "Éjkék", de = "Nachtblau" }   # a név más nyelveken

[dark]                    # sötét rendszeren; [light] világoson
window = "#141a26"        # az ablakok háttere
text   = "#e6ebf5"
field  = "#0e131c"        # listák és szövegmezők
button = "#1f2838"        # gombok és kiemelkedő részek
accent = "#4c8dff"        # ami ki van választva, hivatkozások
border = "#2b3547"
canvas = "#0a0e15"        # a kép vagy a videó körül

[icons]
one-color = true          # a skin minden ikonja a szöveg színével rajzolódik
```

- **Az `api` és a `name` kivételével minden elhagyható.** A hiányzó szín vagy ikon olyan marad, mint skin nélkül.
- Ha van `[light]` és `[dark]` is, a program „A program színei” beállítást követi. Ha csak az egyik van, mindig azt használja.
- Ha egyik sincs, a skin csak az ikonokat cseréli.
- A halvány `accent` nem baj: ahol szöveg színe lenne, a program addig sötétíti (vagy világosítja), amíg olvasható.
- A színek így írandók: `#rrggbb`. Az `accent` színen lévő szöveg fekete vagy fehér, amelyik jobban olvasható.
- Ha a felhasználó saját színt választott a kép köré, az számít, nem a `canvas`.
- A felhasználó a beállításokban minden színt átírhat, külön a világos és külön a sötét kinézethez. Ez a program beállításaiban marad,
  `[own-colors."midnight".dark]` alatt, ugyanezekkel a nevekkel, és sosem íródik be a skinbe.
- Az ismeretlen kulcsot a program figyelmen kívül hagyja. A túl új `api` számú skint nem használja, és ezt a beállításokban kiírja.

Linuxon a gombok, a mezők és a menük is a skin színeit kapják. Windowson és macOS-en ezek a rendszer világos vagy sötét színeit tartják meg, minden más
a skinét kapja.

## Ikonok

Minden ikon külön SVG-fájl az `icons` mappában, legfeljebb 1 MB. **A fájl neve dönti el, melyik ikont cseréli le.** Ha egy fájl hiányzik vagy
hibás, nem baj: a program a saját ikonját veszi.

**Egy linuxos ikonkészlet (Papirus, Breeze, Adwaita …) ikonjai változtatás nélkül bemásolhatók**, a program ismeri a szokásos nevüket:

- Magukat a fájlokat másold, mappák nélkül. A készletekben minden mérethez külön mappa van; a 22-es vagy a 24-es a jó: `cp -L /usr/share/icons/Papirus/22x22/actions/*.svg icons/`,
  a mappák és a meghajtók a `places` és a `devices` mappában vannak. A `-L` a képeket másolja, nem a hivatkozásokat, amik közül sok csak az.
- Az a fájl, amit a program nem ismer, nem okoz gondot.
- Ha a készlet minden ikonja szürke, írd be: `one-color = true`, különben sötét ablakon alig látszanak.
- Egy név végződhet így is: `-symbolic`, mint a GNOME-ban. Ha mindkettő megvan, az enélküli számít.
- Ha továbbadod a skint, figyelj a készlet licencére, és a nevét meg a licencét írd egy `LICENSE.txt` fájlba a `skin.toml` mellé.

Az ikonok 16 és 48 képpont közötti méretben látszanak, ezért 24-es vagy 32-es négyzetre rajzold őket, és hagyd el az apró részleteket.

Ha `one-color = true`, csak az ikonok alakja számít: a szöveg színével rajzolódnak, sötéten világossal, világoson sötéttel. A program saját
ikonjai, amiket ott használ, ahol a skinnek nincs, megtartják a színüket.

Az ExoImageViewer ikonjai:

| Fájl (`.svg` nélkül) | Hol | Ez is jó |
|---|---|---|
| `batch` | kötegelt feldolgozás | |
| `color-picker` | színválasztó | `color-select` |
| `document-edit` | szerkesztés másik programban; szöveg módosítása | |
| `document-open` | megnyitás | |
| `document-print` | nyomtatás | |
| `document-save` | mentés | |
| `document-save-as` | mentés másként | |
| `draw-area` | rajzolás: egy rész eltávolítása | `select-rectangular` |
| `draw-arrow` | rajzolás: nyíl | |
| `draw-bubble` | rajzolás: szövegbuborék | `edit-comment` |
| `draw-ellipse` | rajzolás: ellipszis | |
| `draw-eraser` | rajzolás: radír | |
| `draw-fill` | rajzolás: kitöltés | `fill-color`, `color-fill` |
| `draw-line` | rajzolás: vonal | |
| `draw-marker` | rajzolás: szövegkiemelő | `draw-highlight` |
| `draw-number` | rajzolás: szám | |
| `draw-pen` | rajzolás: toll | `draw-freehand` |
| `draw-picture` | rajzolás: kép beszúrása | `insert-image` |
| `draw-rect` | rajzolás: téglalap | `draw-rectangle` |
| `draw-redact` | rajzolás: tömör sáv | |
| `draw-select` | rajzolás: kijelölés és mozgatás | `tool-pointer`, `cursor-arrow` |
| `draw-text` | rajzolás: szöveg | `insert-text` |
| `drive` | meghajtó a mappafában | `drive-harddisk` |
| `edit-delete` | eltávolítás | |
| `edit-redo` | újra | |
| `edit-undo` | visszavonás | |
| `folder` | mappa a mappafában | |
| `folder-favorite` | kedvenc mappa | `folder-favorites`, `folder-bookmark` |
| `folder-home` | a saját mappa | `user-home`, `go-home` |
| `folder-pictures` | a képek mappája | |
| `folder-tree` | a mappafa megjelenítése | `view-list-tree`, `view-sidetree` |
| `go-next` | következő kép | |
| `go-previous` | előző kép | |
| `image-draw` | rajzolás a képre | `draw-brush` |
| `magnifier` | nagyítólencse | `edit-find` |
| `state-no` | valami hiányzik (piros X) | |
| `object-flip-horizontal` | vízszintes tükrözés | |
| `object-flip-vertical` | függőleges tükrözés | |
| `object-rotate-left` | forgatás balra | |
| `object-rotate-right` | forgatás jobbra | |
| `only-picture` | csak a kép, sávok nélkül | `image-x-generic` |
| `open-picture` | a kezdőlap nagy képe | |
| `pencil` | saját gomb módosítása | `edit-rename` |
| `place-here` | AI: ezen a gépen (zöld) | |
| `place-internet` | AI: az interneten (narancs) | |
| `place-network` | AI: a saját hálózaton (kék) | |
| `program` | saját gomb kép nélkül | `application-x-executable`, `system-run` |
| `screenshot-all-monitors` | képernyőkép | `applets-screenshooter`, `camera-photo` |
| `select-shape` | a kijelölés alakja | `edit-select-lasso` |
| `settings` | beállítások | `settings-configure`, `configure`, `preferences-system` |
| `show-menubar` | a menüsor megjelenítése | `application-menu`, `show-menu`, `open-menu` |
| `sidebar` | oldalsáv | `sidebar-show-right`, `view-right-pane` |
| `thumbnail-strip` | képsáv | `view-preview` |
| `transform-crop` | vágás | `image-crop` |
| `transform-rotate` | finom forgatás | |
| `transform-scale` | átméretezés | `image-resize` |
| `view-compare` | két kép összehasonlítása | `view-split-left-right`, `view-dual` |
| `view-fullscreen` | teljes képernyő | |
| `view-refresh` | frissítés | |
| `state-yes` | valami megvan (zöld pipa) | |
| `zoom-fit-best` | ablakhoz igazítás | |
| `zoom-fit-width` | szélességhez igazítás | |
| `zoom-in` | nagyítás | |
| `zoom-original` | eredeti méret | |
| `zoom-out` | kicsinyítés | |

Az ExoImageBrowserben és az ExoMotionben ezek is vannak (és a fentiek közül sok közös: `folder`, `settings`, `edit-undo`, `document-open` …):

| Fájl (`.svg` nélkül) | Hol | Program | Szokásos más nevei |
|---|---|---|---|
| `edit-find` | keresés | böngésző | `system-search`, `search` |
| `folder-new` | új mappa | böngésző | `folder-add` |
| `folder-subfolders` | az almappákkal együtt | böngésző | `view-list-tree`, `folder-open` |
| `go-up` | egy mappával feljebb | böngésző | |
| `journal` | napló: mi történt | böngésző | `view-history`, `document-open-recent` |
| `list-add` | hozzáadás | Motion | `add` |
| `marked` | csak a megjelöltek | böngésző | `emblem-favorite`, `bookmark-new`, `bookmarks` |
| `quick-sort` | gyors válogatás | böngésző | `view-task`, `mail-move`, `document-send` |
| `rating` | az értékelés egy csillaga | böngésző | `starred`, `emblem-favorite`, `rating-full` |
| `rating-empty` | meg nem adott csillag | böngésző | `non-starred`, `rating-unrated` |
| `similar-pictures` | hasonló képek | böngésző | `edit-copy`, `edit-duplicate` |
| `theme-dark` | sötét színek | böngésző | `weather-clear-night` |
| `theme-light` | világos színek | böngésző | `weather-clear` |
| `view-columns` | képek oszlopokban | böngésző | `view-column`, `view-dual`, `view-split-left-right` |
| `view-grid` | egyforma méretű képek | böngésző | `view-list-icons`, `view-app-grid` |
| `view-list` | lista | böngésző | `view-list-details`, `view-list-text` |
| `view-more` | menü | böngésző | `overflow-menu`, `view-more-horizontal`, `open-menu` |
| `view-panes` | két panel | böngésző | `view-split-left-right`, `view-dual` |
| `view-rows` | képek sorokban | böngésző | `view-list-compact`, `view-split-top-bottom` |
| `view-sort` | sorrend | böngésző | `view-sort-ascending`, `view-sort-descending` |
| `window-close` | bezárás, elvétel | mindkettő | `dialog-close`, `gtk-close` |
| `audio-volume-high` | hang | Motion | |
| `audio-volume-muted` | némítva | Motion | |
| `audio-x-generic` | fájl kép nélkül | Motion | `folder-music` |
| `media-playback-pause` | szünet | Motion | |
| `media-playback-start` | lejátszás | Motion | |
| `media-playback-stop` | leállítás | Motion | |
| `media-playlist-repeat` | mind ismétlése | Motion | |
| `media-playlist-repeat-song` | egy ismétlése | Motion | `media-playlist-repeat-one`, `media-repeat-single` |
| `media-playlist-shuffle` | keverés | Motion | |
| `media-record` | felvétel | Motion | |
| `media-seek-backward` | kicsit vissza | Motion | |
| `media-seek-forward` | kicsit előre | Motion | |
| `media-skip-backward` | előző fájl | Motion | |
| `media-skip-forward` | következő fájl | Motion | |
| `view-media-playlist` | a fájlok listája | Motion | `playlist`, `media-playlist-append`, `amarok_playlist` |

A `place-here`, a `place-network`, a `place-internet`, a `state-yes` és a `state-no` a színével mond valamit, ezért egy `one-color = true` skinből ezeket érdemes kihagyni.
A program logója nem cserélhető.

## Kipróbálás

1. **Beállítások → Megjelenés → Mappa megnyitása**, és készíts ott egy mappát saját névvel. (A frissítés lecseréli a programmal jött skineket,
   ezért azoknak a másolatát módosítsd.)
2. Az **Újraellenőrzés** újra beolvassa a listát és a kiválasztott skint, akkor is, ha egy fájlt módosítottál.
3. Ha valami nem jó a `skin.toml` fájlban, az oka a lista alatt olvasható.
