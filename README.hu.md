# ExoImageViewer

[English](README.md) · Magyar · [Deutsch](README.de.md)

![A főablak, fele világos, fele sötét](docs/pictures/main-hu.webp)

Gyors képnézegető Linuxra, Windowsra és macOS-re. Megnyitod a fotót, végiglapozod a mappát, vágsz, javítasz, rajzolsz rá,
átalakítod: mindezt egy programban, telepítés nélkül. A 2016-os JSImageViewer utódja.

### [📖 Használati útmutató](docs/guide/hu.md) · [🛠 Fejlesztőknek](docs/developer/hu.md) · [⬇ Letöltés](#letöltés)

- **Gyors.** Rustban készült, nincs benne böngésző. A következő képeket előre betölti, így lapozáskor nem kell várni. [Megmértük](#mennyire-gyors)
- **Testre szabható.** Te választod ki az eszköztár gombjait és a sorrendjüket, a világos vagy sötét kinézetet, a tizenhét skin egyikét, a görgő szerepét és a látható sávokat. Vagy elrejtesz mindent a képen kívül.
- **Sok formátumot ismer.** JPEG, PNG, WebP, GIF, APNG, TIFF, az iPhone HEIC-fotói, AVIF, JPEG XL, SVG, Photoshop (PSD), Krita, GIMP, PDF, DjVu, RAW fotók és mások; Word, Excel, e-könyvek és szövegek egy gombbal letölthető bővítménnyel; videók a rendszer mpv lejátszójával.
- **A képeid nálad maradnak.** Az AI-funkciók a saját gépeden futnak. Semmi nem megy az internetre, hacsak nem nyomsz meg egy olyan gombot, ami ezt kéri.
- **Szabad és nyílt forrású.** GPL-3.0, nincs reklám, nincs fiók, nincs adatgyűjtés. Magyarul, németül és angolul.

## Így néz ki

| Minden kéznél: mappák, kis képek, minden a fotóról | Fény, kontraszt, színek, görbe |
|---|---|
| ![Mappafa, képsáv és oldalsáv](docs/guide/pictures/window-hu.webp) | ![Kép javítása](docs/pictures/adjust-hu.webp) |
| **Nyilak, szövegbuborékok, számok, kitakaró sáv** | **Sok kép egyszerre** |
| ![Rajzolás a képre](docs/pictures/draw-hu.webp) | ![Kötegelt feldolgozás](docs/pictures/batch-hu.webp) |
| **Miben különbözik két kép** | **Animáció a képeidből** |
| ![Két kép, a különbségek pirosak](docs/guide/pictures/compare-hu.webp) | ![Animáció készítése](docs/guide/pictures/animation-hu.webp) |
| **Mást rajzol a befestett részre, a saját gépeden** | **Tizenhét skin** |
| ![Előtte és utána](docs/pictures/change-hu.webp) | ![Négy a skinekből](docs/pictures/skins-hu.webp) |

## Mit tud?

A címek a [használati útmutató](docs/guide/hu.md) részletes leírásához visznek.

| | |
|---|---|
| **[Nézegetés](docs/guide/hu.md#billentyűk-és-egér)** | Lapozás billentyűvel, görgővel vagy a képsávval, mappafa, nagyítás az ablakhoz igazítástól 900%-ig, nagyítólencse, teljes képernyő, csak a kép sávok nélkül; hisztogram, fényképezőgép, expozíció és a hely térképen |
| **[Összehasonlítás](docs/guide/hu.md#két-kép-összehasonlítása)** | Két kép egymás mellett vagy váltva, a különbségek pirossal jelölve |
| **[Szerkesztés](docs/guide/hu.md#szerkesztés)** | Vágás, átméretezés, forgatás, kiegyenesítés (JPEG veszteség nélkül), fény, színek, görbe, javítás egy kattintással, szűrők, szelektív fókusz, vörösszem-javítás, vízjel, RAW fotók |
| **[Rajzolás](docs/guide/hu.md#szerkesztés)** | Nyilak, keretek, szöveg, szövegbuborékok, számok, más képek, és egy tömör sáv, ami végleg eltakar valamit |
| **[Dokumentumok](docs/guide/hu.md#animáció-dokumentumok-és-raw)** | PDF és DjVu oldalanként, a szövegükkel együtt; Word, Excel, PowerPoint, e-könyvek; lefotózott lap egyenesen, simán és fehéren |
| **[Animációk](docs/guide/hu.md#animáció-készítése) és [videók](docs/guide/hu.md#videók)** | GIF, APNG és WebP kockánként, képekből készítve vagy módosítva; videók hangsávval és felirattal, bármelyik kocka képként |
| **[AI a saját gépeden](docs/guide/hu.md#képek-javítása-ai-val)** | Nagyítás, a háttér, tárgyak vagy a zaj eltüntetése, a tárgy kijelölése, szöveg kiolvasása; cím, leírás és címkék, válasz képekről és dokumentumokról; más rajzolása a befestett részre |
| **[Leírás és adatok](docs/guide/hu.md#szerkesztés)** | Cím, címkék, értékelés és a fényképezőgép adatai, magában a fájlban módosítva vagy törölve |
| **[Sok kép egyszerre](docs/guide/hu.md#kötegelt-feldolgozás)** | Tizenöt lépés tetszőleges sorrendben, új nevek, receptek; [parancssorból](docs/guide/hu.md#parancssor) is |
| **[Képernyőkép](docs/guide/hu.md#képernyőkép)** | Az összes monitor valódi képpontokban, egy ablak, egy terület, egy sorozat; készenlétben az óra mellett |
| **[Titkosítás és rejtés](docs/guide/hu.md#titkosítás-és-rejtés)** | Fájlok és mappák jelszóval (age formátum), fájlok képekbe rejtve; a titkosított képek nézhetők és szerkeszthetők, visszafejtve csak a memóriában vannak |
| **[Fájlok](docs/guide/hu.md#fájlok-más-programok-apró-segítségek)** | Tíz kedvenc mappa egy billentyűvel, átnevezés, Kuka, „Megnyitás ezzel”, [nyomtatás](docs/guide/hu.md#nyomtatás) előnézettel, háttérkép, egy fájl bájtjai |
| **[Beállítások](docs/guide/hu.md#a-beállítások-oldalanként)** | Eszköztár, saját gombok, skinek, betűméret, ikon az óra mellett, fájltípusok, bővítmények |

## Mennyire gyors?

![A mért idők](docs/pictures/speed-hu.svg)

| 24 megapixeles fotók | Idő |
|---|---|
| a program indításától addig, amíg a fotó ott van | 195 ms (183-207, öt indítás) |
| a következő, már betöltött fotó | 8 ms (6-17, tizenegy fotó) |

A 0.13-as verzióval mértük, egy laptop (Core 7 240H) virtuális Linuxán; a képernyő frissítése ehhez még hozzájön. A saját gépeden az
`EXOIMAGEVIEWER_TIMING=1 exoimageviewer foto.jpg` írja ki az időket.

## Letöltés

A [kiadások oldalán](https://github.com/JoeSz/ExoImageViewer/releases/latest):

| Rendszer | Fájl |
|---|---|
| Windows 10 / 11 | `exoimageviewer-VERZIÓ-windows-x86_64.zip` |
| Linux, a rendszer Qt 6-jával | `exoimageviewer-VERZIÓ-linux-x86_64.tar.gz` |
| Linux, tartalék: minden egy fájlban | `exoimageviewer-VERZIÓ-linux-x86_64.AppImage` |
| macOS (Apple / Intel) | `exoimageviewer-VERZIÓ-macos-arm64.zip` / `…-x86_64.zip` |

- **Windows:** csomagold ki a `.zip`-et, és indítsd az `exoimageviewer.exe`-t. A külön letölthető `.exe` ugyanaz a program a bővítmények (videó, AI) nélkül.
- **Linux:** csomagold ki a `.tar.gz`-t, és indítsd az `exoimageviewer`-t; az `exoimageviewer.app` és a `plugins` mappa maradjon mellette. A rendszerből
  Qt 6.8 vagy újabb kell hozzá: kipróbálva Ubuntu 26.04, Fedora 44 és Arch alatt. Ha valami hiányzik,
  egy ablak megmondja, mit kell telepíteni.
- **AppImage:** csak arra az esetre, ha a normál program nem indul el; saját Qt-t hoz magával. Előbb futtathatóvá kell tenni (`chmod +x FÁJL`).
- **Windows, macOS:** a fájlok nincsenek aláírva. A rendszer az első indításkor rákérdezhet; a Smart App Control a Windowson
  megtagadhatja az indítást. A macOS-változat magától készül, még senki nem próbálta ki.

A program bármelyik mappából fut. Kérésre beírja magát a Start menübe és a „Megnyitás ezzel” listába, és kérésre frissíti magát.

### Bővítmények

Minden letöltésben benne vannak a saját rendszeréhez való bővítmények, csak az egyetlen `.exe`-ben nincsenek. Egyenként kikapcsolhatók.

| Bővítmény | Honnan jön |
|---|---|
| Videólejátszó, AI-képjavító, AI-asszisztens, AI-képszerkesztő, felhős szolgáltatások (OpenAI kulccsal, a ChatGPT-csomagod), titkosítás és rejtés, PDF és DjVu | benne van minden letöltésben |
| Szöveges dokumentumok (Word, Excel, PowerPoint, e-könyv …) | **Beállítások → Bővítmények → Letöltés** |
| Példabővítmény annak, aki sajátot szeretne írni | minden letöltésben, **kikapcsolva**, amíg be nem kapcsolod |
| Másoké, vagy a sajátod | abba a mappába, amit a **Beállítások → Bővítmények → Mappa megnyitása** mutat; hogyan készül: [fejlesztőknek](docs/developer/hu.md#az-első-bővítmény) |

## Fejlesztőknek

**[Fordítás](docs/developer/building.hu.md)** Ubuntun, Fedorán és Archon, lépésről lépésre · **[a forráskód](docs/developer/code.hu.md)**: mi hol van · **[fejlesztőknek](docs/developer/hu.md)**: áttekintés, tesztelés, az első bővítmény. Amivel bővíthető: [bővítmények](docs/plugins.hu.md) bármilyen nyelven, [skinek](docs/skins.hu.md) programozás nélkül, [fordítások](docs/developer/hu.md#szövegek-és-nyelvek); a változások: [CHANGELOG.md](CHANGELOG.md) (angolul).

Két másik programmal tartozik össze: [ExoImageBrowser](https://github.com/JoeSz/ExoImageBrowser) (fotók rendezése és keresése) és [ExoMotion](https://github.com/JoeSz/ExoMotion) (videók és képernyőfelvétel). Mindegyik magában is működik.

## Licenc

GPL-3.0-or-later ([LICENSE](LICENSE)). A Papirus ikonok a GPL-3.0 alatt vannak ([ui/icons/papirus](ui/icons/papirus)). A szövegolvasó magyar szótövei (`plugins/image-ai/hungarian.words`) Németh László és Godó Ferenc Magyar Ispell szótárából valók, MPL 2.0 vagy LGPL 3 vagy újabb alatt.
