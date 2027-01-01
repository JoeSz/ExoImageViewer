# ExoImageViewer: használati útmutató

Nyelvek: [English](en.md) · Magyar · [Deutsch](de.md)

Az ExoImageViewer gyors képnézegető Linuxra, Windowsra és macOS-re. Képeket, animációkat és dokumentumokat mutat, képeket vág, javít és alakít át, rajzolni lehet rájuk, és képernyőképet készít az összes monitorról.

![A főablak az oldalsávval](pictures/main-hu.webp)

## Első lépések

Képet többféleképpen nyithatsz meg: dupla kattintással a fájlkezelőben, az ablakba húzva, az üres ablak szaggatott mezőjére kattintva vagy a **Ctrl+O** billentyűkkel (ekkor fájlt választasz), vagy így indítva: `exoimageviewer kep.jpg`. Mappát is megadhatsz: az első képe jelenik meg. A mappa többi képe ezután egy gombnyomásra van.

Ha azt szeretnéd, hogy a program ott legyen a rendszer menüjében és a „Megnyitás ezzel” listában: **Eszközök → Beállítások… → Rendszer → Integrálás a rendszerbe**. KDE-n ez az összes monitor képernyőképéhez is kell. Semmit nem telepít, és ugyanez a gomb vissza is vonja.

## Az ablak

![Az ablak, minden bekapcsolva: mappafa, képsáv, oldalsáv](pictures/window-hu.webp)

A kép körül minden ki- és bekapcsolható, a **Nézet** menüben vagy az eszköztár egy gombjával:

| Rész | Mire való |
|---|---|
| **Menüsor**, **eszköztár** | minden funkció; a gombokat te választod ki (**Beállítások → Eszköztár**) |
| **Mappafa** (**F9**), bal oldalt | más mappákba visz, felül a kedvenceiddel |
| **Képsáv** (**G**), alul | a mappa képei egy sorban |
| **Oldalsáv** (**Alt+Enter**), jobb oldalt | három fül, lásd lent |
| **Állapotsor** | név, hányadik kép a mappában, fájlméret, képpontok, képarány, dátum; a jobb szélén a nagyítás |

Az oldalsáv három füle:

- **Adatok:** hisztogram, leírás címkékkel és értékeléssel, minden a fájlról, a fényképezőgépről és az expozícióról, és a hely, ahol a fotó készült. A **Térkép betöltése** kis térképen mutatja; a térképszervert csak ekkor kérdezi meg a program. Az **Összes másolása** az egész listát a vágólapra teszi.
- **Javítás:** fény, kontraszt, színek, szintek és görbe. Az eredmény azonnal látszik, és az **Alkalmaz** gombbal marad meg.
- **Effektusok:** elmosás, pixelezés, élesítés, szelektív fókusz.

A **Nézet** menüben van még: **Mindig felül**, **Keret a kép körül**, a típus, a pozíció és a dátum a képre írva, az, hogy mi látszik az **átlátszó részek** mögött, és **a program színei** (világos vagy sötét).

## Billentyűk és egér

| Billentyű | Mit csinál |
|---|---|
| **→ ↓ PageDown**, **← ↑ PageUp** | következő, előző kép |
| **Home**, **End** | első, utolsó kép |
| **+**, **-** | nagyítás, kicsinyítés |
| **Ctrl+F**, **Ctrl+W** | ablakhoz, szélességhez igazítás |
| **Ctrl+H** | valódi méret, újra: igazítás |
| **1 … 9**, **0** | 100 % … 900 %, a teljes kép |
| **Z** nyomva tartva | nagyítólencse az egérnél |
| **F5** | a mappa és a kép újraolvasása |
| **F11** | teljes képernyő, a sávok nélkül (a menüsor ott is előhívható: **F10**) |
| **Ctrl+C**, **Ctrl+V** | a kép (vagy a kijelölt rész) másolása, a vágólapon lévő kép megjelenítése |
| **Ctrl+S**, **Ctrl+Shift+S** | mentés, mentés másként |
| **Ctrl+Z**, **Ctrl+Y** | visszavonás, újra |
| **R**, **L** | forgatás jobbra, balra |
| **H**, **V** | tükrözés vízszintesen, függőlegesen |
| **T** | fények és színek javítása |
| **D** | rajzolás |
| **C** | két kép összehasonlítása |
| **B** | kötegelt feldolgozás |
| **G** | képsáv |
| **F9** | mappafa a bal oldalon |
| **Ctrl+Shift+X**, **Ctrl+Shift+R** | vágás a kijelölésre, átméretezés |
| **Ctrl+U**, **Ctrl+Shift+U** | finom forgatás, dokumentum optimalizálása |
| **A** | mi látszik az átlátszó részek mögött |
| **F2**, **Delete** | átnevezés, kukába |
| **Ctrl+1 … Ctrl+0**, **Alt+1 … Alt+0** | a fájl másolása, áthelyezése egy kedvenc mappába |
| **Ctrl+E** vagy **F4** | szerkesztés másik programban |
| **Ctrl+Shift+B** | képböngésző: az ExoImageBrowser ugyanerre a képre ugrik, más program a mappát kapja (Beállítások → Általános) |
| **Ctrl+P** | nyomtatás |
| **Alt+Enter** | oldalsáv |
| **Ctrl+Shift+H** | a fájl bájtjai (HEX) |
| **Ctrl+M** vagy **F10** | az elrejtett menüsor vissza |
| **Alt** + aláhúzott betű | egy menü megnyitása, például **Alt+F** a Fájl menüé |
| **Ctrl+,** | beállítások |
| **F1** | ez az útmutató |
| **Esc** | bezárja, ami nyitva van; ha semmi, kilép, vagy visszamegy az óra melletti ikonba (a beállításokban kikapcsolható) |

Az egér: a görgő a következő képre lép, **Ctrl** + görgő nagyít (a beállításokban felcserélhető). A bal gombbal húzva a képet mozgatod, a jobb gombbal húzva kijelölsz belőle egy részt. A kijelölés helye és mérete alul, az állapotsorban számmal is beírható. Ugyanott, jobbra lent a csúszkával is nagyíthatsz: a közepe a 100%. Ha nem egyértelmű, mit mutat az állapotsor egyik része, állj rá az egérrel, és kiírja. Egy sima jobb kattintás menüt nyit a leggyakoribb műveletekkel és a **Megnyitás ezzel** listával.

**A kijelölés alakja** a jobb kattintás menüjében és a **Kép** menüben választható: téglalap, **ellipszis** vagy **szabadkézi** (rajzold körbe a jobb egérgombbal). Húzás közben a **Shift** négyzetet és kört ad. **Kijelölés javítása:** a **Ctrl** és a jobb egérgomb nyomva tartásával rajzold körbe a hibás részt. Ha a kijelölésen kívül kezded, hozzáadja, ha belül, kiveszi. Vágáskor és másoláskor az alakon kívüli rész átlátszó lesz, ezért PNG vagy WebP formátumba mentsd. Az elmosás, a pixelezés, az élesítés és a zajszűrés csak az alakon belül hat. Gombja is van: **Beállítások → Eszköztár**.

A mappa végén a program kiírja, hogy ez az utolsó kép. Ha onnan az elsőre lépjen tovább: **Beállítások → Általános → Az utolsó kép után kezdje újra az elsővel**. A **Beállítások → Fájltípusok** oldalon kikapcsolhatod azokat a típusokat, amelyeket lapozáskor nem akarsz látni, a videókat is egyesével. Ha rákattintasz egy típusra, alul **további végződéseket** írhatsz hozzá (például a JPEG-hez `jps`): az ilyen fájlokat a program ugyanúgy kezeli.

Az eszköztár gombjait te választod ki: jobb kattintás rajta → **Gombok kiválasztása…**, vagy **Beállítások → Eszköztár**. Pipáld ki, amit látni szeretnél (a mentés másként, a nyomtatás, a visszavonás, az átméretezés és még néhány gomb alapból rejtve van), a sorokat pedig húzással teheted sorrendbe (vagy a kijelöltet a **Fel** és a **Le** gombbal). Keskeny ablakban a ki nem férő gombok a **»** listájába kerülnek.

**Saját gombok:** a **Beállítások → Eszköztár → Gomb hozzáadása…** bármilyen programot az eszköztárra tesz. Válaszd ki a programot, a nevét és az ikonját a program magától átveszi (vagy adj meg egy saját képet). A paramétereknél a `{file}` a látható fájlt, a `{folder}` a mappáját jelenti; nélkülük a program fájl nélkül indul. Az új gomb a lista végére kerül, onnan húzd oda, ahová szeretnéd. A ceruzával módosítod, a kukával törlöd.

Ha csak a képet szeretnéd látni: a **Csak a kép** gomb (vagy ugyanez a **Nézet** menüben) egy kattintással elrejti a menüsort, az eszköztárat, az állapotsort, az oldalsávot és a képsávot. Vissza: jobb kattintás a képre, legfelül **A sávok visszakapcsolása**. Pontosan azok jönnek vissza, amelyek előtte látszottak, akkor is, ha közben bezártad a programot.

**Mappafa:** az **F9**, a **Nézet → Mappafa** vagy az eszköztár gombja bal oldalon megmutatja a gép mappáit. Felül a kedvenc mappáid vannak (**Beállítások → Kedvenc mappák**), alattuk a saját mappád és a meghajtók. Egy mappára kattintva annak a képei jönnek; a háromszög vagy a dupla kattintás kinyitja. A fa mindig azt a mappát jelöli, amelyiknek a képeit nézed. A szélét húzva szélesebb lesz. Új mappák az **F5** után jelennek meg.

**Képsáv (G):** alul egy sorban a mappa képei, az ablak teljes szélességében (gomb az eszköztáron, vagy **Nézet → Képsáv**). Kattints egy képre, és az jelenik meg; a görgő vagy a képek alatti csík mozgatja a sort. A sáv felső szélét húzva a képek nagyobbak vagy kisebbek lesznek; dupla kattintásra visszaáll a szokásos méret.

## Két kép összehasonlítása

![Két kép egymás mellett, a különbségek pirosak](pictures/compare-hu.webp)

A **C** (vagy **Nézet → Két kép összehasonlítása**) ezt a képet és a következőt mutatja együtt.

- **Egymás mellett**, vagy **Váltva** ugyanazon a helyen: a **szóköz** váltogatja őket, így a kis különbség is feltűnik.
- **Együtt mozog:** a nagyítás és a hely mindkettőn ugyanaz. Az **Egész kép** újra teljes egészében mutatja mindkettőt.
- A **Különbségek (D)** pirosra festi az eltérő képpontokat, és kiírja, hány százalék tér el. A **Tűrés** a JPEG halvány zaját hagyja figyelmen kívül. Maguk a képek nem változnak.
- A képek melletti nyilakkal másik kép tehető a helyükre, az **Ezt a lomtárba** pedig kidobja a rosszabbikat.

## Szerkesztés

![Rajzolás a képre](pictures/draw-hu.webp)

- **Vágás:** jelölj ki egy részt a jobb egérgombbal, majd **Ctrl+Shift+X**. A kijelölés számai az állapotsorban be is írhatók.
- **Átméretezés… (Ctrl+Shift+R):** szélesség és magasság képpontban; a **Méretarány megtartása** a másik oldalt is vele változtatja.
- **Forgatás és tükrözés:** **R**, **L**, **H**, **V**. A **Finom forgatás… (Ctrl+U)** a ferde horizontot teszi egyenessé, tizedfokos lépésekben; a sarkok levághatók, lehetnek átlátszók, vagy kaphatnak egy színt.
- A **Kép javítása…** megnézi a képet, és magától javítja a fényt, a kontrasztot, a párásságot és a színeket: **Természetes**, **WOW** (mint egy képeslap) vagy **Sötét kép** (ez a zajt is elsimíthatja). Az erőssége állítható.
- A **Szöveg…** és a **Vízjel…** szöveget vagy képet tesz (például a logódat PNG-ben) egy sarokba, középre vagy bárhová: betűtípus, méret, szín, fedés és háttér. A **Mentés alapértelmezettként** megjegyzi a következő alkalomra és a kötegelt feldolgozáshoz.
- **Szűrők:** szürkeárnyalat, szépia, negatív, sötétebb, világosabb.
- Az **elmosás, a pixelezés és az élesítés** az oldalsáv **Effektusok** fülén van. Ha van kijelölés, csak az a rész változik.
- **Rajzolás (D):** nyíl, vonal, keret, ellipszis, kiemelő, toll, szöveg, szövegbuborék, sorszám, tömör takarócsík, radír, kitöltés és másik kép. Minden elem átállítható, amíg az **OK** gombot meg nem nyomod, és a kitöltésen kívül mindegyik mozgatható is. A kijelölt elemet a fölötte lévő **kerek fogóponttal** forgathatod (**Shift**: 15 fokonként), vagy beírhatod a szögét; ez a nyílra, a képre és a szövegre is igaz. Kép a gombbal, **Ctrl+V**-vel vagy egy fájl behúzásával kerül be.
- **Szövegbuborék:** nyomd meg az egeret azon, amit magyarázol, húzd arrébb a buborékot, és írd be a szöveget. A hosszú szöveg magától több sorba törik. A dobozt húzva a buborék hegye a helyén marad; a hegyét a saját fogópontjával viheted máshová. A **Kitöltve** nélkül fehér lesz, színes kerettel.
- **Radír:** átlátszóvá teszi a képet és az addigi rajzot. A JPEG nem tud átlátszóságot: ott a mentésnél beállított háttérszín kerül a helyére.
- **Kitöltés:** kattints egy területre, és az összefüggő, hasonló színű rész megkapja a választott színt. A **Tűrés** csúszkával állítod, mennyire hasonlítson; a már kitöltött terület is követi.
- **Javítás (T):** fények, kontraszt, színek, színárnyalat, szintek és görbék. Minden csúszka mellett szám is van, amit átírhatsz. A **Kép → Kép javítása…** magától csinálja.
- **Finom forgatás (Ctrl+U):** a **Szélek levágása** levágja a ferde széleket; a világos keret mutatja, mi marad.
- **Dokumentum optimalizálása…:** a lefényképezett lapból szabályos téglalap lesz, és ha kéred, fehér papír, árnyékok nélkül. **Görbe vagy gyűrött lap** (nyitott könyv, gyűrt számla): ugyanott a **Görbe lap kisimítása (AI)** gomb az egész lapot kiegyenesíti. Ehhez egyszer le kell tölteni a modellt (32 MB, **Kép → AI → Modellek…**). Utána a sarkokkal a széle levágható, és választható a fehér papír. A **Mégse** a kisimítást is visszavonja. Akkor a legjobb, ha a képen a lap mind a négy széle látszik.
- **Leírás, címkék, értékelés:** a tulajdonságok (**Alt+Enter**) „Leírás” kártyáján a **Szerkesztés**. Minden magába a fájlba kerül (JPEG, PNG, WebP, TIFF), így más programok is látják; maga a kép nem változik. Linuxon a Dolphin is megkapja. Az AI-program által talált címkék más színűek.
- **Amit egy AI-program talált:** a „Leírás” kártya azt is mutatja, amit például a photo-describe a képbe írt: a második nyelvet, a hely nevét, és hogy a kép egy sorozat része-e. A **Beállítások → Nézet → A photo-describe adatbázisa is kell** kapcsolóval egy külön kártya hozzáteszi, ami csak a szkript adatbázisában van meg (a képen olvasható szöveg, a kép fajtája, a hasonló képek). Mindig az számít, ami magában a képben van, az adatbázisba pedig a program nem ír.
- **A fotó adatai (EXIF):** ugyanott a „Részletek” kártyán a **Szerkesztés**. Átírható a készítés ideje, a hely, a gép, az objektív, a záridő, a megjegyzés és a többi szöveg vagy szám. Ha rosszul járt a gép órája, a **−1 óra** és a **+1 óra** gomb eltolja. A helyhez koordinátát vagy egy térképoldal címét is bemásolhatod. A **Hely törlése** és a **Minden adat törlése** előbb rákérdez, mert nem vonható vissza. JPEG, PNG, WebP és TIFF fájlnál működik; a kép maga nem változik.
- **RAW előhívása…**, vörösszem-javítás, **Szöveg…**, **Vízjel…** és a szűrők a **Kép** menüben vannak.
- **Vörösszem-javítás** (**Kép** menü): kattints a vörös pupillára, vagy nyomd meg az **Automatikus (AI)** gombot. Az megkeresi az arcokat, és csak a vörös szemeket javítja ki. Minden szem külön visszavonható. A gombhoz egy kis modell kell (0,2 MB), a program letölti, ha a **Beállítások → AI-képjavító** oldalon kéred. A kép nem hagyja el a gépedet.
- **Szelektív fókusz…** elmossa a hátteret, és csak egy részt hagy élesen, mint egy nagy fényerejű objektív. Jelöld ki a jobb egérgombbal, aminek élesnek kell maradnia; ellipszissel vagy szabadkézi alakkal a legszebb. Kijelölés nélkül a kép közepe marad éles. Az **Átmenet** azt adja meg, milyen lassan megy át az éles rész az elmosottba. A **Tárgy kijelölése (AI)** gomb magától körberajzolja, amiről a kép szól.
- **Rajzolás közben** az oldalsáv fényei, színei és effektjei is használhatók. Ha csak egy részre kell egy effekt, húzz a **Shift** és a jobb egérgomb nyomva tartásával, vagy nyomd meg a rajzpanel **Terület kijelölése** gombját.

![Szelektív fókusz: csak a kiválasztott rész marad éles](pictures/focus-hu.webp)

**Mentés:** a **Ctrl+S** rákérdez, majd felülírja a fájlt, a **Ctrl+Shift+S** újat készít más helyre vagy más formátumban. Mielőtt nem mentett módosítás veszne el, a program szól. A fényképezőgép adatai, a leírás és a színprofil megmaradnak. A **Mentés másként** minden alkalommal megkérdezheti a minőséget, vagy mindig a **Beállítások → Mentés** értékeit használja.

A menüpont, az ikon vagy a billentyű, amivel egy szerkesztőpanelt megnyitottál, be is zárja, ha még nem változtattál semmit.

![Fények és színek az oldalsó panelen](pictures/adjust-hu.webp)

![A leírás, a címkék és az értékelés szerkesztése](pictures/notes-hu.webp)

A csak elforgatott, tükrözött vagy vágott JPEG minőségromlás nélkül mentődik. Jelszó vagy név elrejtésére a tömör takarócsíkot használd, ne a homályosítást vagy a pixelesítést: azokat néha vissza lehet fejteni.

## Animáció, dokumentumok és RAW

A GIF, WebP és APNG animációk maguktól elindulnak. A **szóköz** megállítja őket, a **,** és a **.** kockánként léptet. Ha az egér a kép fölött mozog, a kép alsó szélén megjelenik egy csík: a kerek gombot húzva bármelyik képkockához odamehetsz, előre és vissza. Az **Eszközök → Animáció készítése…** képekből készít újat, vagy meglévőt módosít.

![Egy PDF-fájl, oldalanként](pictures/document-hu.webp)

A PDF és a DjVu oldalanként látszik. Lapozni az ablak alján lehet, vagy **Shift + görgővel**; a **Ctrl+G** egy megadott oldalra ugrik. A görgő magában itt is a következő fájlra lép. Egy oldal képként is elmenthető, és nyomtatható.

**A dokumentum szövege:** a **Szerkesztés → Az oldal szövege…** és **Az egész dokumentum szövege…** ablakba írja a szöveget, onnan másolható vagy menthető. Ha egy oldalnak nincs saját szövege (beszkennelt lap), az **AI-képjavító** olvassa ki a képből; ehhez a „Szöveg kiolvasása” modell kell.

**Szövegek, Office-fájlok, e-könyvek:** a **Szöveges dokumentumok** bővítmény egy gombnyomásra töltődik le: **Beállítások → Bővítmények**. Ezeket mutatja:

- Word, Excel, PowerPoint (a régieket is), OpenDocument (LibreOffice), RTF
- EPUB, FB2 és másolásvédelem nélküli MOBI
- HTML, Markdown, CSV, TXT, XML, JSON, INI, YAML, TOML

Ez belepillantásra való: a szöveg, a táblázatok és a képek látszanak, de a tördelés eltérhet az eredetitől, a PowerPoint-diák elrendezése is. Hosszú táblázatból az első 20 000 sor látszik. Nem futtat le semmit, és semmit nem tölt le az internetről.

A TXT, HTML, XML és a többi egyszerű szöveg lapozáskor kimarad, hogy ne zavarjon a képek között. A **Beállítások → Fájltípusok → Dokumentumok** fülön egyenként bekapcsolhatók. Közvetlenül megnyitva mindig látszanak.

A RAW fotók (CR2, CR3, NEF, ARW, RAF, ORF, RW2, DNG) azonnal megjelennek, előhívni a **Kép** menüből lehet őket.

### Animáció készítése

![Az animációk ablaka](pictures/animation-hu.webp)

Az **Eszközök → Animáció készítése…** külön képekből készít animációt, a **Nézet → Animáció → Animáció szerkesztése…** pedig azt nyitja meg, amelyiket éppen látod.

1. Tegyél bele képeket a felső gombokkal, vagy húzd őket az ablakba. A kész animációt kockákra bontja.
2. Állítsd be a sorrendet. A kijelölt kockák kettőzhetők, eltávolíthatók, megfordíthatók (**Visszafelé**), vagy **Oda-vissza** is lejátszhatók.
3. Add meg **egy kocka idejét**, mindre vagy csak a kijelöltekre, és azt, hányszor ismétlődjön.
4. Ha kell: forgatás, tükrözés, legnagyobb szélesség és magasság, vagy minden kocka levágása arra a részre, amit az egérrel bekeretezel.
5. Válassz formátumot: a **GIF** mindenhol megnyílik, de kockánként csak 256 színe van, az **APNG** minden színt tud, és nagyobb, a **WebP** adja a legkisebb fájlt. Az ablak kiírja, kb. mekkora lesz a fájl.

A **Kockák mentése képként…** fordítva működik: minden kockából külön fájl lesz.

## Videók

A videók (MP4, MKV, WebM, MOV, AVI és mások) a mappa képei között vannak. A **Videólejátszó** bővítmény játssza le őket: a programmal együtt jön, és a rendszered **mpv** lejátszóját használja. A bővítmény vagy az mpv nélkül a lapozás kihagyja a videókat, minden más ugyanúgy működik. A **Beállítások → Állapot** oldal mutatja, hogy mindkettő megvan-e, és hogyan szerezheted be az mpv-t. Ott egy gomb telepíti (Linux) vagy letölti (Windows, 55 MB). A bővítményt a **Beállítások → Bővítmények** oldalon kapcsolhatod ki.

A Fedora néhány videófajtát kihagy, például a HEVC-t, amilyet sok telefon készít. A program ilyenkor szól, és egy gomb pótolja őket az RPM Fusion csomagforrásból.

- Ha egy videóra lapozol, azonnal látszik belőle egy állókép. Ha egy másodpercig ott maradsz, a videó hang nélkül gyorsan végigpörög: 30 hely, másodpercenként négy. A legfeljebb 10 másodperces videó egyszerűen lefut. Kikapcsolni a **Beállítások → Fájltípusok** oldalon lehet.
- A **szóköz** vagy egy kattintás a videóra az elejétől játssza le, hanggal. Újabb **szóköz** vagy kattintás: szünet. A végén visszaugrik az elejére. A kép alján lévő sávval bárhová ugorhatsz, a négyzet visszavisz az elejére.
- A **↑** és a **↓** 5 másodpercet lép előre vagy vissza (**Shift**-tel egy percet). **Shift** és **←**, **→** vagy görgő: 10 másodperces ugrás, **Ctrl**-lal egy perc. A **,** és a **.** egy-egy képkockát lép, az **M** a hangot kapcsolja ki és be. A **←**, a **→** és a görgő magában itt is a következő fájlra lép.
- A **jobb egérgomb** a videó saját menüjét nyitja meg: lejátszás, leállítás, hangsáv, felirat, a képkocka új ablakban, megnyitás más programmal.
- A **fényképezőgép** képként nyitja meg a látott képkockát, és utána minden megy rajta, ami egy képen. A mellette lévő gomb **új ablakban** nyitja meg: a videó a helyén marad, így jöhet a következő képkocka. A **Ctrl+C** a képkockát másolja, a **Mentés másként** elmenti.

## Képek javítása AI-val

A **Kép → AI** menü kis neurális hálókkal dolgozik: nagyít, és közben kipótolja a hiányzó részleteket, eltávolítja a hátteret, eltüntet egy tárgyat, kitisztítja a zajos képet, vagy kiolvassa a szöveget. Minden a saját gépeden történik, a kép sehová nem megy el.

1. Nyisd meg a **Kép → AI → Modellek…** pontot, és nyomd meg a **Letöltés** gombot. Magától a program semmit nem tölt le. Az első modellel együtt a futtató is lejön (kb. 20 MB).
2. A menüben ezután megjelenik, amit az adott modell tud.

- **Nagyítás, gyors** (5 MB): hamar kész van, de a finom részeket (fű, levelek, távoli házak) kissé elsimítja.
- **Nagyítás, részletes** (67 MB): ezek is szépek maradnak, de sokkal lassabb. Videókártya nélkül egy nagy fotó több percig is tarthat; a kép fölött látszik, mennyi van hátra, az **Esc** leállítja.
- **2×** és **4×**: ennyiszeres lesz a szélesség és a magasság is. Az eredmény egy lépés, a **Ctrl+Z** visszavonja.
- A részleteket a modell **kitalálja**. Szép képhez jó, de egy olvashatatlan rendszámból vagy egy apró arcból nem lesz hiteles.
- **Háttér eltávolítása** (123 MB): csak az marad meg, amiről a kép szól, a többi átlátszó lesz. Tiszta fotóknál (tárgy, ember, autó) működik a legjobban; ha a háttér ugyanolyan színű, mint a tárgy, hibázhat. PNG vagy WebP formátumba mentsd, mert a JPEG nem tud átlátszó lenni. Videókártya nélkül kb. 4,5 GB szabad memória kell hozzá.
- **Tárgy kijelölése** (ugyanaz a modell): a kijelölés pontosan a tárgy körvonalára kerül, a lyukakat is kihagyja. Utána bármit csinálhatsz vele: szelektív fókusz, elmosás, körbevágás, másolás. Ha a képen több minden van, előbb rajzolj egy téglalapot a köré, ami kell. Az **Effektusok** panelen is van hozzá gomb.
- **Tárgy eltüntetése** (208 MB): alul megnyílik egy panel. Fesd át a tárgyat a bal egérgombbal, vagy rajzold körbe, majd nyomj **Entert**. A program kitalálja, mi lehet mögötte. Az árnyékát is fesd át. A panel nyitva marad, jöhet a következő; a **Ctrl+Z** előbb a jelölést, aztán az eltüntetést vonja vissza. A jobb egérgomb mozgatja a képet, a görgő nagyít. A kisebb tárgyak nyomtalanul eltűnnek, egy nagyon nagynál a pótolt rész kicsit elmosódott lehet.
- **Zaj és JPEG-hibák** (77 MB): eltünteti a sötétben készült fotók szemcséit és az erősen tömörített JPEG-ek kockáit. Az **enyhe** meghagy egy kis szemcsét, így természetesebb. Ha előbb **kijelölsz egy részt** a jobb egérgombbal, csak azt javítja, és sokkal hamarabb kész: videókártya nélkül egy nagy fotó több percig tart.
- **Szöveg kiolvasása** (82 MB): megkeresi és kiolvassa a képen lévő szöveget, a ferdét és a függőlegest is, és egy ablakban adja, ahonnan másolható. A hasábokat egymás után, a táblázatokat soronként. Ha kijelölsz egy részt, csak azt olvassa. Latin betűs nyelvekhez való, a magyar ő és ű betűknél szótár is segít. Kézírásra nem való, és fontos számokat mindig ellenőrizz.
- Ha van megfelelő videókártya, azzal számol, különben a processzorral. A végén az állapotsor kiírja, melyik volt. A **Beállítások → Bővítmények → AI-képjavító** oldalon a processzor is kiválasztható, és ott állítható a **modellek mappája** is. Alapból a program adatai közötti `models` mappa (**Beállítások → Tárolás**). Ha az adatok a program mellett vannak, és az egész mappát átviszed másik gépre, a modellek is ott lesznek.

### Egy rész átrajzolása

![Előtte és utána: világítótorony ott, ahol be volt festve](pictures/change-hu.webp)

A **Kép → AI → Egy rész átrajzolása…** mást rajzol oda, ahol befested a képet: a faház helyére egy templomot, az üres padra egy macskát. Fesd át a részt a bal egérgombbal vagy rajzold körbe, írd be, mi legyen ott, és nyomd meg a **Rajzold meg** gombot. **Csak a befestett rész változik**, a kép többi pontja ugyanaz marad. Ha nem tetszik, **Visszavonás**, és kérd újra: minden alkalommal kicsit mást rajzol. Angolul írt kéréssel a legtöbb modell pontosabb.

Ehhez egy rajzoló modellt futtató program kell: a [Lemonade](https://lemonade-server.ai), a [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp) szervere vagy a [ComfyUI](https://github.com/Comfy-Org/ComfyUI), például a FLUX.2 klein 4B modellel. Az **Automatic1111**, a **Forge** és az **SD.Next** is jó, ha az `--api` kapcsolóval indul.

**A legegyszerűbb:** a **Beállítások → Bővítmények → AI-képszerkesztő** oldalon a **Beállítás helyettem…** gomb. Megmutatja, mennyit tölt le és hova, és az igen után letölti a ComfyUI-t a modellel, beállítja és elindítja. A letöltés megszakítható, a modell letöltése onnan folytatódik, ahol abbamaradt. Egy gombbal törölhető.

Ha már van ilyen programod, indítsd el, és ugyanitt válaszd ki a modellt. Az **Ezzel indítható** sorban megadhatod az indító fájlját is: ha nem fut, a rajzoló panelen **Indítás** gomb lesz, és ha a pipát bekapcsolod, magától is elindul. Amit a néző indított, az vele együtt leáll. A kérés mezője a felső szélénél húzva nagyítható; **Enter**: új sor, **Ctrl+Enter**: rajzolás. A menüpont csak akkor látszik, ha már választottál modellt.

**Ha az AI-programjaid közös mappában tartják a modelleket** (például `~/.ai/models`), a néző magától megtalálja, és ő is oda tölt: a ComfyUI modelljeit a `comfyui`, a sajátjait az `exoimageviewer` almappába. Ami ott van, azt nem tölti le újra. A mappa a **Beállítások → Bővítmények → AI-képjavító** oldalon írható át vagy kapcsolható ki. Ha a ComfyUI-d már fut, de nincs hozzá való modellje, a néző csak a modellt tölti le.

A ComfyUI-ban három fájl kell hozzá a `models` mappában: a FLUX.2 klein (`diffusion_models`), a Qwen3 szövegértő (`text_encoders`) és a `flux2-vae` (`vae`). Munkafolyamatot nem kell összeraknod, azt a program küldi. A gépedet vagy a saját hálózatodat semmi nem hagyja el. Csak ha megengeded (lásd: „Internetes modellek”), akkor használható az OpenAI vagy más, vele egyező szolgáltatás a saját kulcsoddal; az a befestett rész környékét kapja meg.

### Cím, leírás és címkék nyelvi modellel

Ha fut nálad **Ollama**, **LM Studio** vagy **Lemonade** egy képet értő modellel, az megírja a kép címét, leírását és címkéit.

**A legegyszerűbb:** a **Beállítások → Bővítmények → AI-asszisztens** oldalon a **Beállítás helyettem…** gomb. Megmutatja, mennyit tölt le és hova, és az igen után letölti az Ollamát egy képet értő modellel (Qwen3.5), beállítja és elindítja. A letöltés megszakítható, később onnan folytatódik, ahol abbamaradt. Ez az Ollama akkor indul, amikor kell, a nézővel együtt leáll, és egy gombbal eltávolítható. Ha már van saját Ollamád, a program azt használja, és semmit nem változtat rajta. Ugyanitt bármelyik másik modellt is letöltheted az ollama.com-on használt nevével.

1. Az oldalsáv **Leírás** kártyáján nyomd meg a **Leírás AI-val** gombot (vagy **Kép → AI → Leírás készítése…**). Első alkalommal a program megkeresi a futó kiszolgálót, és választ egy modellt.
2. A kártyán látod, hol tart: betöltés, leírás angolul, majd fordítás, mindegyik mellett az idővel. A korábbi futásokból azt is tudja, mennyi szokott lenni. Közben lapozhatsz, a **Leállítás** bármikor megszakítja.
3. A szöveg a szerkesztő mezőkbe kerül. **Amit te írtál, azt nem írja felül:** az AI szövege alatta jelenik meg, a **Csere** gombbal válthatsz. Javítsd át, és **Mentés**. Mentés nélkül semmi nem kerül a fájlba.

- **Hol fut a modell?** A kártyán jelzés mutatja: zöld ház = ez a gép, kék = a saját hálózatod. Narancssárga felhő = az internet. Ilyet a program csak akkor használ, ha a beállításokban engedélyezed, és a jelzés már a gombon ott van, mielőtt bármit elküldenél.
- **Beállítások → Bővítmények → AI-asszisztens:** a képet néző és a fordító modell, a nyelv, a kép mérete és a kérés szövege. A nagyobb kép pontosabb, de lassabb leírást ad.
- **Kérdés a képről:** a Leírás kártya **Kérdés…** gombja (vagy **Kép → AI → Kérdés a képről…**). Írd be, mire vagy kíváncsi, például „Milyen épület ez?”. A választ másolhatod, vagy beteheted a leírásba.
- **Szöveg fordítása:** a kiolvasott szöveg ablakában a **Fordítás** gomb, a képről, PDF-ből és dokumentumból kiolvasott szöveghez is. Az **Eredeti** gomb visszahozza a kiolvasottat.
- **Beszédes fájlnév:** átnevezésnél (**F2**) a **Név AI-val** gomb. Ha a képnek van címe, előbb azt ajánlja fel. Ha tudni, mikor készült, a dátum kerül az elejére, így a sorrend megmarad. A név csak akkor változik, ha megnyomod az **Átnevezés** gombot.
- A leírás és a válasz tévedhet. Olvasd el, mielőtt mented.

### Internetes modellek

A néző a saját gépeden futó modellekkel dolgozik, és **amíg meg nem engeded, egyetlen kép sem megy ki az internetre**. Ha mégis ilyen modellt szeretnél, az AI-asszisztens vagy az AI-képszerkesztő oldalán a „Meddig mehet a kép” beállításnál válaszd „Az internetre is” lehetőséget. A programnak csak egyetlen része tud kimenni, a **Felhős szolgáltatások** bővítmény. Ha a **Beállítások → Bővítmények** oldalon kikapcsolod, semmi nem küldhető el.

- **OpenAI kulccsal:** add meg az ott kapott API-kulcsot. Minden kép pénzbe kerül. Leír, válaszol, dokumentumot olvas, és képrészt is átrajzol.
- **A ChatGPT-csomagod** (Plus vagy Pro): válaszd a listában a **ChatGPT**-t, és nyomd meg a **Folytatás a ChatGPT-vel** gombot. A böngésződben megnyílik az OpenAI oldala, ott jelentkezel be és engedélyezed; a jelszavadat a program sosem látja. Külön nem kerül semmibe, a kérdések a csomagod keretéből mennek. A **Használat kezelése** megmutatja, mennyi fogyott, a **Kijelentkezés** visszavonja az engedélyt. A csomag leír és válaszol, de rajzolni nem tud. Hogy melyik csomaghoz és melyik országban jár, azt az OpenAI dönti el.
- **Más szolgáltatás,** amelyik az OpenAI nyelvén beszél: a címe a „Más cím” mezőbe, `https://` kezdettel, és a kulcsa.

A kulcs és a bejelentkezés a rendszer jelszótárában van (KDE Wallet, Windows Hitelesítőadat-kezelő, macOS Kulcskarika), nem fájlban. Narancssárga felhő jelöl mindent, ami elhagyná a gépedet, még a küldés előtt.

### Dokumentumok és képernyőképek

A **Kép → AI** menüben nyitott dokumentumnál megjelenik a **Dokumentum: összefoglalás, kérdés, táblázat…** pont. PDF-nél, DjVu-nál, Word- és Excel-fájlnál, e-könyvnél és szövegfájlnál is működik.

- **Összefoglalás:** a lényeg legfeljebb tíz pontban, az oldalszámokkal.
- **Kérdés:** például „Mennyi a felmondási idő?”. Ha a dokumentumban nincs benne, azt mondja meg.
- **Adatok táblázatban:** például egy számláról a dátum, a cég és az összeg. A táblázat kimásolható, vagy CSV-fájlba menthető.

A hosszú dokumentumot a modell részenként olvassa el, ez sokáig tarthat; egyetlen oldal is választható. A beolvasott lapokhoz a szövegkiolvasó modellje is kell. A modell tévedhet: ami fontos, azt ellenőrizd a megadott oldalon.

A **Képernyőkép magyarázata** elmondja, mit jelent, amit látsz, például egy hibaüzenet. Ha előbb kijelölsz egy részt, csak azt nézi.

## Titkosítás és rejtés

Az **Eszközök → Titkosítás és rejtés** menüben öt dolog van. Mindegyik a saját gépeden fut, és az eredeti fájlokat soha nem törli és nem írja felül.

- **Fájlok titkosítása…** Fájlok vagy egész mappák jelszóval. Egy mappában külön lehet titkosítani minden fájlt (a `képek` mellé `képek.age` mappa készül, ugyanúgy felépítve), vagy az egész mappa egyetlen fájl lesz (`képek.tar.gz.age`). A formátum az [age](https://age-encryption.org), ezt más programok is megnyitják.
- **Titkosított fájlok visszafejtése…** Az ilyen fájlokat és mappákat nyitja meg újra.
- **Titkosított képek nézése:** az egyenként titkosított képek (`kép.jpg.age`) visszafejtés nélkül is megnyithatók, úgy, mint a többi: dupla kattintással vagy lapozással. Az elsőnél a néző jelszót kér (kulcsfájl is megadható), a következőkön magától kipróbálja. A jelszó és a visszafejtett kép **csak a memóriában van**, lemezre nem kerül, és kilépéskor eltűnik; korábban a **Képek jelszavainak elfelejtése** menüponttal törölheted. A miniatűrök sávjában csak egy lakat látszik, amíg nincs jó jelszó; utána maga a kép, a jobb felső sarkában egy kis lakattal. A leírás, a fényképezőgép adatai és maga a kép is a szokásos módon szerkeszthető: a **Mentés** ugyanazzal a jelszóval újra titkosítja a fájlt, olvasható változat soha nem kerül a helyére. Csak a **Mentés másként** készít nem titkosított másolatot, ezt az ablak címe is kiírja. Képenként kb. egy másodperc kell, a jelszó szándékosan lassú ellenőrzése miatt. (Ha kevés a memória, a rendszer a memória egy részét a saját lapozófájljába teheti; ezt egyetlen program sem tudja megakadályozni. Lemeztitkosítás véd ellene. Amit a vágólapra másolsz vagy kinyomtatsz, arról a rendszer is tarthat másolatot.)
- **Fájlok elrejtése képekben…** A fájl titkosítva, észrevétlenül kerül bele egy vagy több képbe. Mielőtt bármi elkészül, látod, melyik képbe mennyi jut. A nagy PNG- és WebP-képekbe fér a legtöbb, a JPEG-be kevesebb. Ha több kép kellett hozzá, **mindegyikre szükség van** a visszaszerzéshez.
- **Rejtett fájlok keresése…** Add meg a képeket vagy a mappát és a jelszót, a többit megkeresi. A `crypt-tool-stego` eszközzel elrejtett fájlokat is megtalálja.
- **Rejtett adat észlelése…** Jelszó nélkül nézi meg, van-e egy fájlban olyasmi, ami egy képhez nem kell: a vége után álló archívum, ismeretlen rész, vagy az egyszerűbb rejtőprogramok nyoma a legalsó bitekben. A képpontok egy-egy bitjét képként is megmutatja. Amit ez a program a képpontokba rejt, azt így nem lehet észrevenni.

![Titkosított képek a jelszó megadása után: kis zöld lakat jelzi őket](pictures/sealed-hu.webp)

![Egy fájl elrejtése két képben](pictures/hide-hu.webp)

A jelszó mellé vagy helyett **kulcsfájl** is választható: bármilyen fájl, amelynek egyetlen bájtja sem változhat meg. **Elfelejtett jelszóval vagy elveszett kulcsfájllal senki sem tudja megnyitni a fájlt.** A jelszót a program nem menti el.

A rejtett fájlt tartalmazó képet csak fájlként másold. Ha egy üzenetküldő vagy egy képszerkesztő újra elmenti, a rejtett fájl elveszik. A „kép mögé” rejtés több helyet ad, de aki megnézi a fájl felépítését, látja, hogy van ott valami.

## Nyomtatás

![A nyomtatás ablaka](pictures/print-hu.webp)

A **Ctrl+P** ablaka előnézetben mutatja a papírt. Itt állíthatod be:

- **Méret:** eredeti méret, a papírhoz igazítva, a teljes lap kitöltve, vagy saját méret centiméterben vagy hüvelykben (elég az egyik oldalt beírni, a másik követi).
- **Hely a papíron:** kilenc hely közül választhatsz. Ha a kép kitölti a lapot, ezzel döntöd el, melyik része maradjon meg.
- **Margók**, papír, álló vagy fekvő lap, példányszám. A nyomtató által el nem érhető szél mindenképp üresen marad.
- **A kép alatt:** a fájlnév és a dátum (a fénykép készítésének napja, ha nincs, akkor a fájlé).

A **Nyomtatás…** a rendszer nyomtatási ablakát nyitja meg, ott választod ki a nyomtatót. A **Gyors nyomtatás** azonnal az alapértelmezett nyomtatóra küld.

## Kötegelt feldolgozás

![Sok kép egyszerre](pictures/batch-hu.webp)

A **B** (vagy **Fájl → Kötegelt feldolgozás…**) sok képet alakít át egyszerre. Tegyél fájlokat vagy mappákat a listába (rá is húzhatod őket), a füleken válaszd ki, mi történjen, majd **Indítás…**. Mielőtt bármit kiírna, a program elmondja, mit fog tenni, és bármikor leállítható. **Az eredetik változatlanok maradnak**, hacsak mást nem kérsz.

### Mit tud

Pipáld ki a szükséges lépéseket. Fentről lefelé futnak; húzással átrendezhetők.

| Lépés | Mit csinál |
|---|---|
| **Tájolás javítása** | úgy forgatja a képet, ahogy a fényképezőgép feljegyezte; JPEG-nél veszteség nélkül |
| **Forgatás / tükrözés** | 90, 180 vagy 270 fokkal, vízszintesen, függőlegesen; JPEG-nél veszteség nélkül |
| **Szélek levágása** | az egyszínű széleket vágja le, például a szkenneltekről, vagy a fekete sávokat |
| **Kivágás adott alakra** | képarányra (például 3:2 vagy 16:9) vagy képpontban megadott méretre; te mondod meg, melyik rész maradjon |
| **Átméretezés** | szélesség, magasság, keret vagy százalék; a **Csak kicsinyítés** a kis képeket békén hagyja |
| **Zajszűrés** | csak annyira simít, amennyire zajos a kép, az élek maradnak |
| **Kép javítása** | fény, kontraszt, párásság és színek: **Természetes**, **WOW** vagy **Sötét kép** |
| **Auto kontraszt / szintek** | a legsötétebb pont fekete, a legvilágosabb fehér lesz; a „szintek” a színelcsúszást is eltünteti |
| **Fények és színek** | fényesség, kontraszt, gamma, telítettség, színárnyalat, piros, zöld, kék |
| **Szürke, szépia, negatív** | |
| **Elmosás**, **Élesítés** | az élesítés átméretezés után a legjobb |
| **Átlátszó részek kitöltése** | egy színnel |
| **Vászonméret** | helyet ad a kép köré, semmit nem vág le |
| **Keret** | választható színnel és szélességgel |
| **Vízjel** | az, amit a **Kép → Vízjel…** ablakban elmentettél |

**Metaadatok:** maradhatnak, törölhető csak a helyadat, vagy minden a színprofilon kívül. A helyadat az XMP-ből és a fájlba rejtett videókból, második képekből is törlődik. A készítő és a szerzői jog minden fájlba beírható, a fájl dátuma pedig lehet a felvétel napja.

### Új nevek

Az **A fájlok átnevezése** egy mintából készíti az új nevet. A lista azonnal mutat minden új nevet, és pirossal jelöli, ami nem jó.

| A mintában | Ez lesz belőle |
|---|---|
| `$F`, `$E` | a régi név, a végződés |
| `$Y`, `$y`, `$M`, `$D` | év (2026, 26), hónap, nap |
| `$H`, `$m`, `$S` | óra, perc, másodperc |
| `$w`, `$h` | szélesség, magasság |
| `###` | számláló, annyi számjeggyel, ahány jel van; a kezdete és a lépésköze megadható |
| `$$` | maga a $ jel |

A `$Y-$M-$D_###` mintából `2026-07-14_001.jpg` lesz. A dátum a felvételé, ha nincs, a fájlé. A régi nevekben egy szöveg le is cserélhető.

### Hová kerülnek az új fájlok

A képek melletti `exo-batch` mappába, egy általad választott mappába, vagy az eredetik helyére. Közben át is alakíthatók (JPEG, PNG, WebP, BMP vagy TIFF formátumra), megadható a minőség, és beírható a nyomtatási felbontás (DPI). Ha egy név foglalt, a program kérdez, sorszámot ad, kihagyja a fájlt, vagy felülírja. A lista képeit egy másik kép soha nem írja felül.

### Receptek

A **Mentés másként…** az ablak összes beállítását egy néven menti el. Legközelebb válaszd ki a listából, vagy használd a parancssorból:

```
exoimageviewer --no-gui --batch-recipe "Webre 1920" ~/Képek/nyaralas
```

## Képernyőkép

![A képernyőképek beállításai](pictures/screenshot-hu.webp)

Az **Eszközök → Képernyőkép** az összes monitort, egy monitort, az aktív ablakot (kerettel vagy keret nélkül), egy területet vagy egy rögzített téglalapot fényképez le. A **Beállítások → Képernyőkép** oldalon döntöd el, mi legyen utána: megjelenítés itt, másolás, mentés. A fájltípus PNG, JPEG vagy WebP. Az egérmutató is rákerülhet a képre, és a program előtte várhat néhány másodpercet (a menüben kapcsolható be). Linuxon a „Ki készítse” sorban választod ki, ki fényképezzen: maga a program a KWinen át (KDE), a Spectacle, az asztal portálja vagy egy tetszőleges program.

**Készenlét az óra mellett:** az ablak eltűnik, és egy ikon marad az óra mellett. A billentyűk (alapból **Ctrl+Print**) minden lenyomása ment egy képet. A **Beállítások → Készenlét** oldalon minden fajta képernyőkép saját billentyűt kaphat. Ehhez kell a „Mentés fájlba”, egy mappa és egy fájlnév. Az ikonra kattintva visszajön az ablak, és a készenlét véget ér.

**Rögzített téglalap:** mindig a képernyőnek ugyanaz a része. Készíts egy képet az összes monitorról, jelöld ki rajta a részt a jobb egérgombbal, majd **Beállítások → Képernyőkép → A kijelölésből**.

Az **Időzített sorozat…** néhány másodpercenként készít egy képet. Ha a **Beállítások → Készenlét** oldalon kap billentyűt, az első lenyomás elindítja, a következő leállítja.

## Fájlok, más programok, apró segítségek

- **Kedvenc mappák:** tíz mappa a **Beállítások → Kedvenc mappák** oldalon. A **Ctrl+1 … Ctrl+0** odamásolja a képet, az **Alt+1 … Alt+0** áthelyezi oda. Így egy egész mappa csak a billentyűzettel szétválogatható.
- **Átnevezés (F2)**, **Áthelyezés a Kukába (Delete)**. A Kuka megkerülésével semmit nem töröl.
- **Megnyitás ezzel** és **Szerkesztés másik programban (Ctrl+E):** a lista a **Beállítások → Programok** oldalon van, mindegyik programhoz megadható, melyik fájltípusokhoz való. Ha a másik program módosítja a képet, a néző magától újra beolvassa.
- **Vágólap:** a **Ctrl+C** a képet vagy a kijelölt részt másolja. A **Ctrl+V** megmutatja a vágólapon lévő képet; ezután módosítható és menthető.
- **Színválasztó** (**Eszközök** menü): az egér alatti színt mutatja; kattintásra rögzíti, így kimásolhatod.
- **Beállítás háttérképként** (**Kép** menü): kitöltve, igazítva, nyújtva, középen vagy mozaikként.
- **Megjelenítés térképen**, **GPS-pozíció másolása** (**Kép** menü): olyan fotóknál, amelyek tudják, hol készültek. A térkép a böngésződben nyílik meg.
- **Mappa megnyitása a képböngészőben (Ctrl+Shift+B):** az [ExoImageBrowser](https://github.com/JoeSz/ExoImageBrowser) programban ugyanarra a képre ugrik, vagy egy általad választott programban nyitja meg a mappát.

## A beállítások oldalanként

![A beállítások](pictures/general-hu.webp)

A **Ctrl+,** nyitja meg. Amit választasz, az **OK** után érvényes; csak a skin és a színei látszanak azonnal. A bal felső keresőmező oldalt és egyes beállítást is megtalál a neve alapján.

| Oldal | Mit találsz ott |
|---|---|
| **Általános** | nyelv, a képek sorrendje, mit csinál az egérgörgő, memória az előtöltéshez, a képböngésző, újrakezdés az utolsó kép után, kilép-e az **Esc**, a betűk mérete, az óra melletti ikon, több ablak egyszerre |
| **Nézet** | az ablak igazodjon-e a képhez, a kép körüli szín, az átlátszó részek, a pontos színek, a nagyító szélessége, melyik sávok látszanak, mi legyen a képre írva, a photo-describe adatbázisa |
| **Megjelenés** | világos, sötét vagy a rendszeré, a gombok és listák kinézete, áttetsző menük, a skin |
| **Eszköztár** | melyik gombok látszanak és milyen sorrendben, saját gombok |
| **Fájltípusok** | melyik típusok jelennek meg lapozáskor, további végződések, a videók gyors végigpörgetése |
| **Programok** | a **Megnyitás ezzel** és a **Ctrl+E** programjai, mindegyikhez a fájltípusai |
| **Mentés** | a JPEG és a WebP minősége, a PNG tömörítése, rákérdezzen-e ezekre a **Mentés másként** |
| **Képernyőkép** | ki készítse, mi legyen utána, egérmutató, várakozás, fájltípus, mappa és név, a rögzített téglalap, a sorozat mappája |
| **Készenlét** | billentyűk mindegyik fajta képernyőképhez |
| **Kedvenc mappák** | a tíz mappa a **Ctrl** és az **Alt** + szám billentyűkhöz |
| **Rendszer** | Start menü és „Megnyitás ezzel”, és hogy melyik fájlban vannak a beállítások |
| **Bővítmények** | itt kapcsolod ki és be őket; alatta minden bővítménynek, amin van mit állítani, saját oldala van. Az AI-bővítményeké azt is kiírja, hol dolgoznak: „(helyi)”, vagy „(internet)”, ha ottani modellt választottál |
| **Tárolás** | hol vannak a program beállításai és adatai |
| **Állapot** | mit használ a program a rendszerből, megvan-e, és hogyan szerezhető be |

**Az óra melletti ikon** alapból ki van kapcsolva. Kapcsold be a **Beállítások → Általános** oldalon, és a program ott marad, amikor bezárod az ablakát: a következő kép gyorsabban nyílik meg. Ilyenkor mindig egy ablak van, az új kép is abban nyílik meg. Az ikonra kattintva visszajön az ablak, a menüjében a **Kilépés** vagy a **Ctrl+Q** fejezi be a programot. Az ablak bezárásakor a titkosított képek jelszavait elfelejti. Az ikon lehet egyszínű és a tálcához igazodó, mindig világos, mindig sötét vagy színes. Egyes asztali környezetekhez (GNOME) bővítmény kell az ilyen ikonokhoz; anélkül a program az ablakával együtt kilép.

Ikon nélkül a **Több ablak egyszerre** dönt: bekapcsolva minden indítás új ablakot nyit, kikapcsolva az új kép a meglévő ablakban nyílik meg.

**Hol tartja a program a dolgait:** két mappában, amelyeket a **Beállítások → Tárolás** oldalon választhatsz meg. Az egyikben a beállítások vannak (a saját ikonokkal, bővítményekkel és skinekkel), a másikban az adatok (letöltött modellek, Ollama, mpv). Mindkettő lehet a program mellett az `exo-data` mappában, a felhasználói mappádban vagy bárhol máshol. Ha átírsz egy helyet, a program megkérdezi, átvigye-e a meglévőket, és a következő indításkor vált. A régi fájlok megmaradnak, amíg azon az oldalon le nem törlöd őket.

- **Régebbi verzióról** az első indításkor minden magától átkerül. Előtte zárd be a régi verzió minden ablakát. Ha valamelyik nyitva van, minden a régi helyén marad, és a program a következő indításkor viszi át.
- **Egy régebbi verzió ezután** már nem találja meg a modelleket, és a korábbi beállításokkal indul.
- **A közös mappában** (`~/.ai`) lévő modellekhez nem nyúl, a ComfyUI pedig mindig a helyén marad, mert áthelyezés után nem indulna el.

![Az eszköztár gombjainak kiválasztása](pictures/toolbar-hu.webp)

![A bővítmények](pictures/plugins-hu.webp)

## Parancssor

Az `exoimageviewer FÁJL` egy képet nyit meg, az `exoimageviewer MAPPA` a mappa első képét.

| Parancs | Mit csinál |
|---|---|
| `exoimageviewer --screenshot all` | képernyőkép az összes monitorról, az ablakban megjelenítve |
| `exoimageviewer --screenshot window --no-gui -o kep.png` | elmenti az aktív ablakot, saját ablak nélkül |
| `exoimageviewer --screenshot rect --rect 0,0,800,600 --pointer` | rögzített téglalap, az egérmutatóval |
| `exoimageviewer --screenshot all --series` | még egy sorszámozott kép a mai mappába |
| `exoimageviewer --standby` | az óra mellett indul |
| `exoimageviewer --no-gui --batch *.jpg --batch-resize 1920 --output-dir kicsi` | kisebb képeket készít |
| `exoimageviewer --help` | az összes kapcsoló |

### Képernyőkép parancssorból

| Kapcsoló | Mit csinál |
|---|---|
| `--screenshot MÓD` | `all` (összes monitor), `monitor`, `window` (ablak), `content` (az ablak keret nélkül), `region` (terület) vagy `rect` (téglalap) |
| `--rect X,Y,SZÉLESSÉG,MAGASSÁG` | a `rect` téglalapja; nélküle a beállításokban lévő |
| `--delay MÁSODPERC` | előtte vár |
| `--pointer` | az egérmutató is a képen van |
| `--no-gui`, `-o FÁJL` | ablak nélkül ment: `.png`, `.jpg` vagy `.webp` |
| `--series` | a következő sorszám a sorozat mappájában; jó az asztal billentyűparancsához |
| `--interval MÁSODPERC`, `--count N` | a `--series` mellé: ennyi másodpercenként egy kép, ennyiszer |

### Kötegelt feldolgozás parancssorból

Mindig a `--no-gui` kapcsolóval. **Először a `--dry-run` kapcsolóval próbáld ki:** ez csak kiírja, mi készülne el.

| Kapcsoló | Mit csinál |
|---|---|
| `--batch FÁJL MAPPA …` | ezek a képek, és minden kép ezekben a mappákban |
| `--batch-recipe NÉV FÁJL MAPPA …` | egy elmentett recepttel; a további kapcsolók elé kerülnek |
| `--batch-recursive` | az almappák is |
| `--batch-fix-orientation` | úgy forgatja a képeket, ahogy a fényképezőgép feljegyezte |
| `--batch-rotate 90`, `180`, `270`, `flip-h`, `flip-v` | forgat vagy tükröz |
| `--batch-resize MÉRET` | `1920` (szélesség), `x1080` (magasság), `1920x1080` (ebbe fér bele), `50%` |
| `--batch-only-shrink`, `--batch-stretch` | soha nem nagyít; pontosan ez a méret, akkor is, ha torzít |
| `--batch-enhance natural`, `wow`, `dark` | javítja a képet; `--batch-enhance-strength 80` százalékban |
| `--batch-watermark` | az elmentett vízjel |
| `--batch-format FORMÁTUM` | átalakítja erre: `jpg`, `png`, `webp`, `bmp` vagy `tiff` |
| `--batch-quality 90`, `--batch-webp-lossless`, `--batch-png fast`, `default`, `best` | hogyan mentse |
| `--batch-remove-gps`, `--batch-remove-metadata` | törli a helyadatot, vagy minden adatot a színprofilon kívül |
| `--batch-artist NÉV`, `--batch-copyright SZÖVEG` | beírja a fájlokba |
| `--batch-file-time` | a fájl megkapja a felvétel dátumát |
| `--batch-name 'MINTA'` | új nevek, lásd: [Új nevek](#új-nevek); a `$` miatt egyszeres idézőjelben |
| `--batch-counter-start N`, `--batch-counter-step N` | a `###` számlálóhoz |
| `--batch-file-date` | a név dátuma a fájlé legyen |
| `--batch-replace MIT MIRE` | szöveget cserél a nevekben |
| `--output-dir MAPPA` | ide kerülnek az új fájlok; nélküle a képek melletti `exo-batch` mappába |
| `--overwrite-originals`, `--trash-originals` | lecseréli az eredetiket, vagy a Kukába teszi őket, miután az új fájl elkészült |
| `--on-conflict stop`, `number`, `skip`, `overwrite` | mi legyen, ha egy név foglalt |
| `--dry-run` | csak kiírja, mi készülne el |

```
exoimageviewer --no-gui --batch ~/Képek/nyaralas --batch-recursive --batch-resize 1920x1080 --batch-only-shrink \
  --batch-format webp --batch-remove-gps --batch-name '$Y-$M-$D_###' --output-dir ~/web --dry-run
```

Az `--integrate` és a `--remove-integration` (Linux) felveszi a programot a Start menübe, illetve kiveszi onnan.

## Kérdések és válaszok

### Milyen fájlokat nyit meg?

JPEG, PNG, WebP, GIF, BMP, TIFF, ICO, HEIC (az iPhone-ok fotói), AVIF, JPEG XL, SVG, PSD és PSB (Photoshop), KRA (Krita), ORA (OpenRaster), XCF (GIMP), PDF, DjVu és a fent felsorolt RAW fájlok. TGA, QOI, PNM, DDS, OpenEXR és Radiance HDR is. A JPEG-et `.jpg`, `.jpeg`, `.jpe` és `.jfif` néven is felismeri, és azt a képet is, aminek nincs kiterjesztése. Menteni JPEG, PNG, WebP, BMP, TIFF és ICO formátumba tud. Egy ICO fájlba több méret kerül, 16-tól legfeljebb 256 képpontig. A HEIC és az AVIF csak megnyitható: a megváltoztatott kép a többi formátum egyikében menthető, a **Kötegelt feldolgozás (B)** pedig egy egész mappányi iPhone-fotóból JPEG-et készít (ott a formátumnál a JPEG-et válaszd).

**A réteges fájloknak** (Photoshop, Krita, OpenRaster, GIMP) a kész képét látod, a rétegeket itt nem lehet külön szerkeszteni. Egy bővítmény olvassa őket, ami a programmal jön: a **Photoshop, Krita, GIMP** (**Beállítások → Bővítmények**). A Photoshop és a Krita a kész képet is elmenti a rétegek mellé; ha valaki ezt kikapcsolta (a Photoshopban „Maximize compatibility”), a fájl nem mutatható meg. A GIMP nem menti el, ezért a rétegeket a néző rakja össze: átlátszóság, maszkok, csoportok és rétegmódok. Két dolog hiányzik: a szűrők, amelyeket a GIMP 3 a réteg mellett tárol, és a „Szín törlése” mód.

### Jók a színek?

Egy képben lehet **színprofil**: ez mondja meg, mit jelentenek a számai. Az Adobe RGB-re állított fényképezőgépek és a telefonok (Display P3) mást használnak, mint a szokásos sRGB, és ha egy program ezt nem veszi figyelembe, az ilyen kép kicsit fakó. A néző elolvassa a kép profilját, és azt a jelet is, amit sok fényképezőgép profil helyett csak az EXIF-adatokba ír.

- **A képernyőn** a színeket a monitorodéra számolja át: Windowson a Windows színkezelésében kiválasztott profillal, Linuxon X11 alatt azzal, amit az asztal beállított. Wayland alatt a monitorra eső részt maga az asztal végzi. macOS-en a monitor profilját még nem használja.
- **Maga a kép nem változik.** Szerkesztve és JPEG, PNG, WebP vagy TIFF formában mentve megtartja a profilját és minden színét. A BMP és az ICO nem tud profilt tárolni, ott a színek sRGB-re váltanak; ugyanígy a nyomtatott kép, a vágólapra másolt kép és a háttérkép.
- Az oldalsáv a **Színprofil** sorban mutatja a profil nevét, ha az nem sRGB.
- A **Beállítások → Nézet → Pontos színek** kikapcsolja, összehasonlításhoz.

### Mik azok a bővítmények?

További funkciók az **Eszközök → Bővítmények** menüben, vagy további fájlfajták. A videólejátszó, az AI-képjavító, valamint a PDF és DjVu bővítmény a programmal együtt jön, és be van kapcsolva. A **Szöveges dokumentumok** a Kezelés oldalon egy gombbal tölthető le, és ott távolítható el; a letöltött fájlja a `plugins/text-documents/downloaded` mappába kerül. A többit mások készítik, egy ilyen bővítmény egy mappa: a **Beállítások → Bővítmények** oldalon látható mappába kell tenni, és ugyanott lehet bekapcsolni. Mindent megtehet, amit bármely más program, ezért csak olyat kapcsolj be, amiben megbízol. Így készül egy ilyen: [plugins.md](https://github.com/JoeSz/ExoImageViewer/blob/main/docs/plugins.hu.md).

### Lehet más színeket és ikonokat?

![Négy a tizenhét skinből](pictures/skins-hu.webp)

Igen: **Beállítások → Megjelenés**. A programmal tizenhét skin jön. Az **Éjkék** (sötét), a **Papír** (világos) és a **Nagy kontraszt** a színeket cseréli, a **Vonalas ikonok** az ikonokat, a többi tizenegy (Breeze, Fluent, Garuda, Solar, Suite, Pastel, FM Color, Plump, Flat Color, Poly, Ultimate) mindkettőt, pasztell színekkel. A **Szalon** a képböngésző (ExoImageBrowser) kinézete. Kattintásra azonnal látszik, de csak az **OK** után marad meg. Sajátot is készíthetsz: a skin egy mappa vagy egy zip fájl, benne egy szövegfájl a színekkel és ha akarod, SVG ikonok, program nincs benne. A letöltött zipet nem kell kicsomagolni, csak a **Mappa megnyitása** gombbal megnyíló mappába kell tenni. Így készül: [skins.md](https://github.com/JoeSz/ExoImageViewer/blob/main/docs/skins.hu.md). Windowson és Macen a beviteli mezők megtartják a rendszer világos vagy sötét színét.

**Egy skin minden színét te magad is átírhatod**, bármikor: **Beállítások → Megjelenés → A skin színei**. Kattints egy színre, és válassz másikat, vagy írd be így: `#c58be6`. Minden ablakon azonnal látszik, és az **OK** után marad meg. Minden skin megőrzi a saját változtatásait, külön a világos és külön a sötét kinézethez; a mellette lévő gomb eltünteti őket. A skin fájljaihoz a program nem nyúl.

**Az ikonok** egy másik skinből is jöhetnek: **Beállítások → Megjelenés → Ikonok**. A színek a kiválasztott skinéi maradnak.

### Mi van valójában egy fájlban?

![Egy fotó bájtjai, a részei színezve](pictures/hex-hu.webp)

Az **Eszközök → A fájl bájtjai (HEX)…** (**Ctrl+Shift+H**) a megnyitott kép minden bájtját megmutatja, és lapozáskor követi a képet. A részek színesek: EXIF, cím és címkék, színprofil, kis előnézet, képadatok, és ami a kép vége után áll (például a mozgó fotó videója). A listában egy részre kattintva odaugrik. Kereshetsz szöveget vagy bájtokat (`FF D8`), ugorhatsz egy címre, egérrel kijelölhetsz és másolhatsz.

**Bájtok átírása:** ezt bekapcsolva írhatsz is a fájlba, a bájtok vagy a szöveg oszlopába (**Tab** vált köztük). **Felülírás** közben a fájl mérete nem változik, a **Delete** nullát ír; **Beszúrás** közben (**Insert** billentyű) a beírt bájtok közé kerülnek, a **Delete** pedig kiveszi a kijelöltet. Ami változott, piros vonal van alatta. **Ctrl+Z** és **Ctrl+Y** visszavon és újra megtesz, **Ctrl+V** beilleszt. A listában egy részre duplán kattintva az egész részt kijelöli, így például a kép vége utáni adatok könnyen kivehetők. A fájlhoz a program csak a **Mentés…** után nyúl, és előbb megkérdezi, hogy felülírja-e, vagy új fájlba mentse. Rossz bájttal a kép tönkremehet, ezért érdemes új fájlba menteni.

### Küld valamit az internetre?

Magától nem. Három dolog használ hálózatot, és csak akkor, ha megnyomod a gombját: a fotó térképe (OpenStreetMap), az újabb verzió keresése és letöltése (GitHub), valamint az AI-modellek letöltése (Hugging Face, Python Package Index). A képeid nem mennek el a gépedről. Egy kivétel lehet, és csak akkor, ha te engedélyezed: az AI-asszisztens „Meddig mehet a kép” beállítása alapból csak ezt a gépet engedi, de megengedheted a saját hálózatodat vagy az internetet is.

### Linuxon nem indul el

A letöltött fájlnál előbb engedélyezni kell a futtatást: `chmod +x FÁJL`, vagy a fájlkezelőben a tulajdonságainál. A normál programnak a rendszerből kell a Qt 6.8 vagy újabb és a fontconfig. Ha valami hiányzik, egy ablak megmondja, mi az, és mutatja a telepítő parancsot. Az AppImage-ben ezek a könyvtárak benne vannak.

### Normál program vagy AppImage?

A normál program két fájl egy mappában: az `exoimageviewer`, ezt indítod, és mellette az `exoimageviewer.app`. Gyorsabban indul, kevesebb memóriát használ, és a rendszer Qt 6-ját használja. Az AppImage egyetlen fájl. Az AppImage magával hozza a Qt-t és a KDE Breeze kinézetét, Qt 6 nélküli rendszerekre. A kinézetet a **Beállítások → Gombok és listák kinézete** sorban változtathatod meg.

### Hogyan kapok újabb verziót?

**Súgó → Névjegy → Újabb verzió keresése**, majd **Frissítés most**. A program letölti az új fájlt a GitHubról, ellenőrzi, és próbaképpen egyszer elindítja. Csak ezután cseréli le a régit. Ha bármi nem sikerül, a régi verzió marad. Macen, és ahol a mappa írásvédett, csak a letöltési oldalra visz a gomb.

### Hol vannak a beállítások?

Általában a program mellett, az `exo-data/viewer/settings` mappában. Ha oda nem lehet írni, a saját mappádban: Linuxon `~/.config/exo/viewer`, Windowson `%APPDATA%\exo\viewer`. A fájl neve `settings-linux.toml` vagy `settings-windows.toml`. A helyét a **Beállítások → Tárolás** oldalon látod, és ott is változtathatod meg.

### Mennyi memóriát használ?

A megnyitott kép kitömörítve van a memóriában, ezért sokkal több kell neki, mint a fájlnak. A két következő és a két előző kép előre betöltődik. Ha kevés a memória, semmit nem tölt be előre. A korlát a beállításokban van.
