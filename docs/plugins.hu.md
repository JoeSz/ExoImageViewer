# Bővítmény írása

[English](plugins.md) · Magyar · [Deutsch](plugins.de.md)

Rövidebb kezdés, egy kész kis példával: [Az első bővítmény](developer/hu.md#az-első-bővítmény).

Egy bővítmény új menüpontokat tesz az **Eszközök → Bővítmények** menübe. Egy mappa, benne egy `plugin.toml` fájllal és egy programmal vagy könyvtárral. A néző ezeket a
mappákat a beállításfájlja melletti `plugins` mappában (**Beállítások → Bővítmények → Mappa megnyitása**) és a program melletti `plugins` mappában keresi. Minden bővítmény ki van kapcsolva, amíg
a felhasználó be nem kapcsolja; csak a projekt sajátjai működnek kezdettől fogva: a videólejátszó, az AI-képjavító, az AI-asszisztens, az AI-képszerkesztő, a titkosítás és rejtés, a PDF és DjVu, a Photoshop, Krita és GIMP, a felhős szolgáltatások, és a szöveges
dokumentumok, amelynek a programja egy gombnyomásra a `plugins/text-documents/downloaded` mappába töltődik le.

Két fajtája van:

| | `program` | `library` |
|---|---|---|
| Mi ez | önálló program | egy `.so`, `.dll` vagy `.dylib`, ami a nézőbe töltődik be |
| Hogyan kapja a képet | mindkettő által látott memóriában (egy másolat) | a képpontok címeként (másolat nélkül) |
| Ha összeomlik | csak a művelet nem sikerül | a néző is bezárul |
| Nyelvek | bármi | bármi, aminek van C-felülete |

A [plugins](../plugins) mappa két példája (`example-program`, `example-library`) ugyanazt csinálja, mindkét fajtából egy. Mindegyik egyetlen forrásfájl. Az első a programmal együtt jön: **Beállítások → Bővítmények → Példabővítmény**, kikapcsolva, amíg be nem kapcsolod.

## plugin.toml

```toml
api = 2                     # programnál; könyvtárnál api = 1
type = "program"            # vagy "library"
name = "Image upscaler"
version = "0.1.0"
file = "image-upscaler"     # a .exe, .so, .dll vagy .dylib végződést a rendszer szerint kapja
keep_running = true         # csak programnál: a következő műveletre is megmarad, munka nélkül legfeljebb öt percig

[[action]]
id = "upscale-4x"
label = "Enlarge 4x"        # a menüben látható szöveg
input = "image"             # vagy "selection" (a kijelölt rész, ha nincs, az egész kép), "path" (csak a fájl neve), vagy "marked"
output = "image"            # vagy "text", "none"; "data": magának a nézőnek szól, a művelet nem kerül a menübe
```

A `file` végződését a néző teszi hozzá a rendszer szerint, így ugyanaz a `plugin.toml` mindenhol jó, de a programot vagy a könyvtárat minden rendszerre
le kell fordítani. Rendszerenként egy csomagot adj, és írd a nevébe a rendszert úgy, ahogy ez a projekt teszi: `NÉV-linux-x86_64.zip`, `NÉV-windows-x86_64.zip`,
`NÉV-macos-arm64.zip`, `NÉV-macos-x86_64.zip`. Ha egy rendszerhez hiányzik a fájl, a **Beállítások → Bővítmények** oldal kiírja, és nem indítja el.

Az `input = "marked"` esetén a néző előbb egy panelt nyit, ahol a felhasználó befest valamit. A bővítmény ekkor 4 csatornát kap, a negyedik ott 0, ahol a felhasználó
festett, mindenhol máshol 255; az eredmény ugyanakkora, a negyedik csatornáját a néző nem használja.

Ha az eredmény egy kép, abból egy visszavonható lépés lesz. Az `input = "selection"` ugyanakkora eredménye a képen belül a helyére kerül
vissza. Ha közben már másik kép van nyitva, az eredmény új ablakban nyílik meg. Egy szöveg saját ablakban jelenik meg.

## Képpontok

Színenként egy bájt, képpontonként 3 (piros, zöld, kék) vagy 4 (és az átlátszóság), felül az első sor. Az eredményben is 3 vagy 4 lehet. A 16 bites és a szürke
képeket a néző előtte átalakítja.

## Könyvtár

A két függvény és a szerkezetek az [exoimageviewer_plugin.h](exoimageviewer_plugin.h) fájlban vannak. A néző külön szálon hívja őket, egyszerre egy
műveletet.

## Program

Üzeneteket olvas a szabványos bemenetéről, és üzeneteket ír a szabványos kimenetére. Egy üzenet egy sor, benne egy JSON-objektum, a fajtája a `type`
mezőben van:

```json
{"type":"progress","value":0.5}
```

- Mindig UTF-8, Windowson is (Pythonban: `sys.stdin.reconfigure(encoding="utf-8")`, és ugyanez a `stdout`-ra). Az üzeneten belül nincs sortörés.
- Minden sort azonnal küldj el (flush).
- Mindkét fél kihagyja azt a fajtát és mezőt, amit nem ismer: egy későbbi változat többet mondhat.
- Ha egy sor nem JSON-objektum, az nem zavar semmit, a néző a saját hibakimenetére írja. A saját megjegyzéseidnek ott a szabványos hibakimenet.
- A 2^53-nál nagyobb egész számok szövegként mennek, mert néhány nyelv kerekíti őket.

| A nézőtől | |
|---|---|
| `run` | csináld ezt: `action` (az `id`), `path` (a fájl, üres, ha a kép még nincs elmentve), `memory`, `width`, `height`, `channels` (a kép; `input = "path"` esetén nincs), `settings` (szövegek név szerint, csak modelles bővítménynél) |
| `memory` | válasz az `image` üzenetre: írd az eredményt a `name` nevű memóriába |
| `cancel` | az eredmény már nem kell; öt másodperc múlva a néző leállítja a programot |

| A programtól | |
|---|---|
| `progress` | `value` 0 és 1 között |
| `image` | memóriát kér az eredménynek: `width`, `height`, `channels` |
| `text` | `text`: eredmény, amit a felhasználó elolvas |
| `data` | `data`: eredmény magának a nézőnek, bármilyen JSON |
| `done` | minden ki van írva |
| `failed` | `reason`, ezt a felhasználó látja; `gigabytes` (szám) mellett: ennyi szabad memória kellene |
| `cancelled` | a `cancel` után |

Egy teljes beszélgetés, a program sorai előtt `<` áll:

```
> {"type":"run","action":"negative","memory":"/proc/1234/fd/17","width":800,"height":600,"channels":3,"path":"/home/me/a.jpg"}
< {"type":"progress","value":0.5}
< {"type":"image","width":800,"height":600,"channels":3}
> {"type":"memory","name":"/proc/1234/fd/18"}
< {"type":"done"}
```

Ha a bemenetnek vége, a nézőnek már nincs szüksége a programra: az magától befejeződik.

Linuxon egy fájl neve olyan bájtokból is állhat, amik nem UTF-8 szöveg. Ilyenkor a `path` csak megjelenítésre jó, mellette pedig ott a `path_bytes`, a bájtok számok listájaként:
`"path":"/a/\ufffd.jpg","path_bytes":[47,97,47,233,46,106,112,103]`.

Egy Python-program, ami a kép méretét szövegként adja vissza (Linuxon és macOS-en `#!/usr/bin/env python3` első sorral ez maga lehet a `file`):

```python
import json, sys

sys.stdin.reconfigure(encoding="utf-8")
sys.stdout.reconfigure(encoding="utf-8")

def say(**message):
    print(json.dumps(message), flush=True)

for line in sys.stdin:
    message = json.loads(line)
    if message["type"] == "run":
        say(type="text", text=f"{message['width']} x {message['height']}")
        say(type="done")
```

A kép sorai hézag nélkül követik egymást (`width * channels` bájt). Így nyitható meg a memória:

- **Linux:** a név egy útvonal, mint a `/proc/1234/fd/17`: nyisd meg fájlként, aztán képezd le vagy olvasd be.
- **Windows:** egy fájlleképezés neve: `OpenFileMapping` és `MapViewOfFile` (Pythonban `mmap.mmap(-1, length, tagname=name)`).
- **macOS:** a név a `shm_open` hívásé, utána `mmap`.

## Szövegek más nyelveken

A `name` és a `label` angol. Németül és magyarul megadható a `name` mellett `names = { de = "…", hu = "…" }` (egy modellnél is), a `label` mellett pedig `labels`.

## Modellek

Azokat a fájlokat, amik túl nagyok ahhoz, hogy a bővítménnyel jöjjenek, a `plugin.toml` nevezi meg. A néző kilistázza őket a **Beállítások → Bővítmények** oldalon, a felhasználó
gombnyomására letölti, összeveti az ellenőrzőösszeget, és kérésre törli őket. Az ilyen bővítmény műveletei a **Kép → AI** menüben vannak, mindegyik csak akkor, ha minden modell megvan, ami kell hozzá (`needs`).

```toml
[[action]]
id = "upscale-2"
label = "Enlarge 2×"
needs = ["upscale"]         # modellek id-je

[[model]]
id = "upscale"
name = "Enlarge"
license = "BSD-3-Clause"
page = "https://example.org"    # itt lehet olvasni róla
engine = false              # true: ez futtatja a modelleket; az elsővel együtt töltődik le, és minden művelethez kell

[[model.file]]
name = "upscale.onnx"       # a helye a bővítmény modelljeinek mappájában
address = "https://example.org/v1/upscale.onnx"
size = 4866396              # a kész fájl mérete bájtban, és az SHA-256 összege
sha256 = "924ebad6532777303582d4ce7811849b88869231a3ae7093e0f21200249df8d5"
system = "linux-x86_64"     # csak ha egy rendszerhez való: "windows-x86_64", "macos-aarch64" …
part = { at = 2654, size = 7205021 }    # csak ha egy .zip egyik fájlja: hol vannak a tömörített bájtjai
```

Egy modelles program minden `run` üzenettel megkapja ezeket a `settings` mezőben:

| | |
|---|---|
| `models` | a mappa a fájlokkal |
| `device` | `graphics` vagy `processor`: amit a felhasználó szeretne |

és a `done` előtt küldheti ezt: `{"type":"used","device":"graphics","reason":""}` (vagy `processor`): az állapotsor ekkor kiírja a felhasználónak (`reason`: miért nem a videókártya volt, lehet
üres).

## Lejátszó

Egy program olyan fájlokat is megmutathat, amiket a néző nem ismer. Ilyenkor `[action]` helyett (vagy mellett) `[player]` része van. Eddig egyetlen ilyen van, a
[plugins/video-player](../plugins/video-player), a lenti tulajdonságok neve pedig az mpv-é. Ez a rész a néző egy új változatával még
megváltozhat.

```toml
[player]
types = ["mp4", "mkv"]      # a fájlnevek végződései

[player.library]            # csak ha kell neki egy a rendszerből: a néző megkeresi, és a Beállítások → Állapot oldalon kiírja, ha hiányzik
name = "mpv"
linux = "libmpv.so.2"
windows = "libmpv-2.dll"
macos = "libmpv.2.dylib"
```

A néző a könyvtár helyével indítja a programot (üres, ha nem kell neki):

| Indítás | |
|---|---|
| `play` könyvtár | futva marad, és a lent leírt módon beszél |
| `still` könyvtár oldal fájl | ezt mondja: `{"type":"picture","width":320,"height":180}`, e sor után kiírja a képpontokat (egyenként 4 bájt, legfeljebb `oldal` nagyságban), és befejeződik |
| `version` könyvtár | ezt mondja: `{"type":"version","text":"…"}`, és befejeződik |

Az üzenetek olyanok, mint fent:

| A nézőtől | |
|---|---|
| `open` | másik fájl: `path` (és `path_bytes`, lásd fent) |
| `close` | nincs több fájl |
| `picture` | mostantól ebbe a memóriába (`memory`) rajzolj: két kép, egyenként `width` × `height`, egymás után, képpontonként 4 bájt; a `number` ennek a memóriának a neve a továbbiakban |
| `taken` | a `number` számú memória `place` helyén (0 vagy 1) lévő kép már megjelent, a helye újra használható |
| `grab` | írd a most látható képet ebbe a memóriába (`memory`), ekkora `width` és `height` méretben |
| `set` | `property`, `value` (szöveg): `pause`, `volume`, `mute`, `aid`, `sid` … |
| `do` | `command`, szövegek listája: `["seek","10","relative+exact"]`, `["frame-step"]` … |

| A programtól | |
|---|---|
| `opened` | `path` |
| `failed` | `path`, `reason` |
| `shown` | megvan az első kép, vagy egy `seek` utáni |
| `is` | `property`, `value` (szöveg): `time-pos`, `duration`, `pause`, `eof-reached`, `dwidth`, `dheight`, `track-list` … |
| `ready` | a `number` számú memória meg van nyitva |
| `frame` | elkészült egy kép: `number`, `place` |
| `grabbed` | `done`: true vagy false |
| `error` | `reason`: nem tudja folytatni |

## Dokumentum

Egy program oldalanként is megmutathat fájlokat. Ilyenkor `[document]` része van:

```toml
[document]
types = ["pdf", "djvu"]     # a fájlnevek végződései; a nézőnek ismernie kell a típust (crates/exoimage-core/src/filetypes.rs)
```

A [plugins/document-host](../plugins/document-host) könyvtár az egész alábbi beszélgetést elintézi: egy Rustban írt bővítmény csak egy függvényt ad neki, ami megnyit egy fájlt, és
megmondja az oldalak méretét, kirajzolja egy oldal részeit, és megadja az oldal szövegét. A [plugins/pdf-djvu](../plugins/pdf-djvu) és a
[plugins/text-documents](../plugins/text-documents) is ezzel készült.

A néző egyszer indítja el a programot, paraméterek nélkül, és minden fájlt abban nyit meg. Az üzenetek olyanok, mint fent. Az `id` egy szám, amit a néző ad egy megnyitott fájlnak:

| A nézőtől | |
|---|---|
| `open` | `id`, `path` (és `path_bytes`, lásd fent), `password` (eleinte üres) |
| `draw` | `id`, `memory`, `length` (a memória hossza), `page`, `page_width`, `page_height`, `x`, `y`, `width`, `height`: az oldal ekkora képpontban; rajzold ebbe a memóriába az `x`, `y` helyen kezdődő részt, képpontonként 4 bájttal, fehér alapon |
| `text` | `id`, `page` |
| `close` | `id` |

| A programtól | |
|---|---|
| `opened` | `id`, `title`, `author`, `pages`: minden oldal szélessége és magassága pontban, `[[595,842],[595,842]]` |
| `refused` | `id`, `reason` (`password`, `encryption`, `too-large`, `damaged`, vagy `io`, az üzenettel a `detail` mezőben) |
| `drawn` | `id`, `done`: true vagy false |
| `text` | `id`, `text`; `null`: az oldalnak nincs saját szövege |

Az oldalak számozása 0-tól indul. A fájlok függetlenek egymástól: egy hosszú nem várakoztathat meg egy másikat. A program magától befejeződik, ha néhány percig nem volt
dolga; a néző újra elindítja.

## Más formátumú képek

Egy program olyan fájlokat is beolvashat, amelyeket a néző nem ismer, és átadhatja a képet. Ehhez egy `[pictures]` rész kell:

```toml
[pictures]
types = ["psd", "kra", "xcf"]   # fájlnév-végződések
```

Eddig egy ilyen van, a [plugins/layered-pictures](../plugins/layered-pictures), és a néző pontosan ezeknél a fájloknál kérdezi: Photoshop, Krita, OpenRaster és
GIMP. Mindenhol tőle jön a kép, ahol a program képet tölt be (az ablak, a bélyegképek, a kötegelt feldolgozás); a bővítmény nélkül az ilyen fájlok kimaradnak a mappából.

A beszélgetés ugyanaz, mint egy műveletnél: `run`, benne `action = "picture"` és a `path`, kép nélkül. A program `image` üzenettel válaszol, a képpontokat beírja a
kapott memóriába, és `done` a vége; vagy `failed` egy `reason` szöveggel. Még két üzenet lehetséges:

| A programtól | |
|---|---|
| `deep-image` | `image` helyett: színenként 16 bit, két bájt, az alacsonyabb elöl |
| `profile` | `data`: a képpontok színprofilja (ICC) Base64-ben, a `done` előtt |

Ha a fájl titkosítva volt, csak a memóriában van, és nem kerülhet lemezre: ilyenkor a `path` üres, a `settings` pedig tartalmazza a `content` (a fájlt tartalmazó
memória neve) és a `length` (a bájtok száma) értéket.
