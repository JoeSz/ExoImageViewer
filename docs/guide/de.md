# ExoImageViewer: Benutzerhandbuch

Sprachen: [English](en.md) · [Magyar](hu.md) · Deutsch

ExoImageViewer ist ein schneller Bildbetrachter für Linux, Windows und macOS. Er zeigt Bilder, Animationen und Dokumente, schneidet Bilder zu, verbessert sie und wandelt sie um. Außerdem können Sie auf Bildern zeichnen und Bildschirmfotos aller Monitore aufnehmen.

![Das Hauptfenster mit der Seitenleiste](pictures/main-de.webp)

## Erste Schritte

So öffnen Sie ein Bild: Doppelklick im Dateimanager, in das Fenster ziehen, im leeren Fenster auf das gestrichelte Feld klicken oder **Strg+O** drücken (dann wählen Sie eine Datei) oder `exoimageviewer bild.jpg` starten. Auch ein Ordner ist möglich: Dann erscheint sein erstes Bild. Zu den anderen Bildern des Ordners kommen Sie mit einem Tastendruck.

Damit das Programm im Menü des Systems und unter „Öffnen mit“ erscheint: **Werkzeuge → Einstellungen… → System → In das System integrieren**. Unter KDE ist das auch für das Bildschirmfoto aller Monitore nötig. Es wird nichts installiert, und dieselbe Schaltfläche macht es wieder rückgängig.

## Das Fenster

![Das Fenster, alles eingeschaltet: Ordnerbaum, Bilderleiste, Seitenleiste](pictures/window-de.webp)

Alles um das Bild herum lässt sich ein- und ausschalten, im Menü **Ansicht** oder mit einer Schaltfläche der Werkzeugleiste:

| Teil | Wofür |
|---|---|
| **Menüleiste**, **Werkzeugleiste** | alle Funktionen; die Schaltflächen wählen Sie selbst (**Einstellungen → Werkzeugleiste**) |
| **Ordnerbaum** (**F9**), links | führt in andere Ordner, Ihre Lieblingsordner stehen oben |
| **Bilderleiste** (**G**), unten | die Bilder des Ordners in einer Reihe |
| **Seitenleiste** (**Alt+Eingabe**), rechts | drei Register, siehe unten |
| **Statusleiste** | Name, Nummer im Ordner, Dateigröße, Pixel, Seitenverhältnis, Datum; ganz rechts der Zoom |

Die drei Register der Seitenleiste:

- **Informationen:** Histogramm, Beschreibung mit Schlagwörtern und Bewertung, alles über die Datei, die Kamera und die Belichtung, und der Ort der Aufnahme. **Karte laden** zeigt ihn auf einer kleinen Karte; erst dann wird ein Kartenserver gefragt. **Alles kopieren** legt die ganze Liste in die Zwischenablage.
- **Anpassen:** Licht, Kontrast, Farben, Tonwerte und die Gradationskurve. Das Ergebnis ist sofort zu sehen und bleibt mit **Anwenden**.
- **Effekte:** weichzeichnen, verpixeln, schärfen, selektiver Fokus.

Im Menü **Ansicht** finden Sie außerdem: **Immer im Vordergrund**, **Rahmen um das Bild**, Typ, Position und Datum auf dem Bild, was hinter **transparenten Bereichen** zu sehen ist, und helle oder dunkle **Farben des Programms**.

## Tasten und Maus

| Taste | Wirkung |
|---|---|
| **→ ↓ Bild ab**, **← ↑ Bild auf** | nächstes, voriges Bild |
| **Pos1**, **Ende** | erstes, letztes Bild |
| **+**, **-** | vergrößern, verkleinern |
| **Strg+F**, **Strg+W** | an das Fenster, an die Breite anpassen |
| **Strg+H** | tatsächliche Größe, noch einmal: anpassen |
| **1 … 9**, **0** | 100 % … 900 %, das ganze Bild |
| **Z** gedrückt halten | Lupe an der Maus |
| **F5** | Ordner und Bild neu lesen |
| **F11** | Vollbild, ohne die Leisten (**F10** zeigt die Menüleiste auch dort) |
| **Strg+C**, **Strg+V** | Bild (oder den ausgewählten Teil) kopieren, Bild der Zwischenablage zeigen |
| **Strg+S**, **Strg+Umschalt+S** | speichern, speichern unter |
| **Strg+Z**, **Strg+Y** | rückgängig, wiederholen |
| **R**, **L** | nach rechts, nach links drehen |
| **H**, **V** | waagerecht, senkrecht spiegeln |
| **T** | Licht und Farben anpassen |
| **D** | zeichnen |
| **C** | zwei Bilder vergleichen |
| **B** | Stapelverarbeitung |
| **G** | Bilderleiste |
| **F9** | Ordnerbaum links |
| **Strg+Umschalt+X**, **Strg+Umschalt+R** | auf die Auswahl zuschneiden, Größe ändern |
| **Strg+U**, **Strg+Umschalt+U** | Feindrehung, Dokument optimieren |
| **A** | was hinter durchsichtigen Stellen zu sehen ist |
| **F2**, **Entf** | umbenennen, in den Papierkorb |
| **Strg+1 … Strg+0**, **Alt+1 … Alt+0** | Datei in einen Lieblingsordner kopieren, verschieben |
| **Strg+E** oder **F4** | in einem anderen Programm bearbeiten |
| **Strg+Umschalt+B** | Bildbrowser: ExoImageBrowser springt zum selben Bild, andere Programme bekommen den Ordner (Einstellungen → Allgemein) |
| **Strg+P** | drucken |
| **Alt+Eingabe** | Seitenleiste |
| **Strg+Umschalt+H** | die Bytes der Datei (HEX) |
| **Strg+M** oder **F10** | ausgeblendete Menüleiste wieder zeigen |
| **Alt** + unterstrichener Buchstabe | ein Menü öffnen, zum Beispiel **Alt+D** für Datei |
| **Strg+,** | Einstellungen |
| **F1** | dieses Handbuch |
| **Esc** | schließt, was offen ist; ist nichts offen, endet das Programm oder geht zurück ins Symbol neben der Uhr (in den Einstellungen abschaltbar) |

Die Maus: Das Mausrad geht zum nächsten Bild, **Strg** + Mausrad vergrößert (in den Einstellungen vertauschbar). Mit der linken Taste ziehen Sie das Bild, mit der rechten wählen Sie einen Teil davon aus. Lage und Größe der Auswahl lassen sich in der Statusleiste auch als Zahlen eingeben. Mit dem Schieberegler rechts daneben vergrößern Sie ebenfalls: In der Mitte sind es 100 %. Was ein Teil der Statusleiste bedeutet, erfahren Sie, wenn Sie den Mauszeiger darauf ruhen lassen. Ein einfacher Rechtsklick öffnet ein Menü mit den häufigsten Aktionen und der Liste **Öffnen mit**.

**Die Form der Auswahl** wählen Sie im Menü der rechten Maustaste und im Menü **Bild**: Rechteck, **Ellipse** oder **Freihand** (umfahren Sie den Teil mit der rechten Taste). **Umschalt** beim Ziehen ergibt ein Quadrat oder einen Kreis. **Auswahl korrigieren:** Halten Sie **Strg** und die rechte Maustaste gedrückt und umfahren Sie den falschen Teil. Beginnen Sie außerhalb der Auswahl, kommt er hinzu, beginnen Sie innerhalb, wird er entfernt. Beim Zuschneiden und Kopieren wird alles außerhalb der Form durchsichtig, speichern Sie daher als PNG oder WebP. Weichzeichnen, Verpixeln, Schärfen und das Entfernen von Rauschen wirken nur innerhalb der Form. Es gibt auch eine Schaltfläche dafür: **Einstellungen → Werkzeugleiste**.

Am Ende eines Ordners meldet das Programm, dass dies das letzte Bild ist. Soll es dann mit dem ersten weitergehen: **Einstellungen → Allgemein**. Auf der Seite **Einstellungen → Dateitypen** schalten Sie die Typen aus, die beim Blättern nicht erscheinen sollen, auch Videos einzeln. Klicken Sie auf einen Typ, um ihm **weitere Endungen** zu geben (zum Beispiel `jps` für JPEG): Solche Dateien werden dann genauso behandelt.

Die Schaltflächen der Werkzeugleiste können Sie selbst wählen: Rechtsklick darauf → **Schaltflächen auswählen…** oder **Einstellungen → Werkzeugleiste**. Haken Sie an, was Sie sehen möchten (Speichern unter, Drucken, Rückgängig, Größe ändern und einige andere sind anfangs ausgeblendet), und ziehen Sie die Zeilen in die gewünschte Reihenfolge (oder verschieben Sie die gewählte mit **Nach oben** und **Nach unten**). In einem schmalen Fenster stehen die Schaltflächen, die nicht passen, in der Liste hinter **»**.

**Eigene Schaltflächen:** **Einstellungen → Werkzeugleiste → Schaltfläche hinzufügen…** bringt jedes Programm in die Werkzeugleiste. Wählen Sie das Programm; Name und Symbol werden übernommen (oder Sie wählen ein eigenes Bild). In den Parametern steht `{file}` für die angezeigte Datei und `{folder}` für ihren Ordner; ohne sie startet das Programm ohne Datei. Die neue Schaltfläche kommt ans Ende der Liste: Ziehen Sie sie an ihren Platz. Mit dem Stift ändern, mit dem Papierkorb entfernen Sie sie.

Wenn Sie nur das Bild sehen möchten: Die Schaltfläche **Nur das Bild** (auch im Menü **Ansicht**) blendet Menüleiste, Werkzeugleiste, Statusleiste, Seitenleiste und Bilderleiste mit einem Klick aus. Zurück geht es mit einem Rechtsklick auf das Bild, ganz oben steht **Leisten wieder einblenden**. Es kommen genau die zurück, die vorher zu sehen waren, auch wenn Sie das Programm zwischendurch geschlossen haben.

**Ordnerbaum:** **F9**, **Ansicht → Ordnerbaum** oder die Schaltfläche in der Symbolleiste zeigt links die Ordner des Computers. Oben stehen Ihre bevorzugten Ordner (**Einstellungen → Lieblingsordner**), darunter Ihr eigener Ordner und die Laufwerke. Ein Klick auf einen Ordner zeigt seine Bilder; das Dreieck oder ein Doppelklick klappt ihn auf. Der Baum markiert immer den Ordner, dessen Bilder Sie sehen. Am Rand ziehen Sie ihn breiter. Neue Ordner erscheinen nach **F5**.

**Bilderleiste (G):** unten in einer Reihe die Bilder des Ordners, so breit wie das Fenster (Schaltfläche in der Werkzeugleiste oder **Ansicht → Bilderleiste**). Ein Klick auf ein Bild zeigt es an; das Mausrad oder der Balken unter den Bildern bewegt die Reihe. Ziehen Sie den oberen Rand der Leiste, um die Bilder größer oder kleiner zu machen; ein Doppelklick darauf stellt die übliche Größe wieder her.

## Zwei Bilder vergleichen

![Zwei Bilder nebeneinander, die Unterschiede sind rot](pictures/compare-de.webp)

**C** (oder **Ansicht → Zwei Bilder vergleichen**) zeigt dieses und das nächste Bild zusammen.

- **Nebeneinander** oder **Abwechselnd** an derselben Stelle: Die **Leertaste** wechselt zwischen ihnen, so fallen auch kleine Unterschiede auf.
- **Gemeinsam bewegen:** Zoom und Ausschnitt sind bei beiden gleich. **Einpassen** zeigt beide Bilder wieder ganz.
- **Unterschiede (D)** färbt jedes abweichende Pixel rot und nennt den Anteil in Prozent. Die **Toleranz** übergeht das leichte Rauschen von JPEG-Dateien. Die Bilder selbst werden nicht geändert.
- Die Pfeile neben den Bildern holen ein anderes an ihre Stelle, und **Dieses in den Papierkorb** wirft das schlechtere weg.

## Bearbeiten

![Auf dem Bild zeichnen](pictures/draw-de.webp)

- **Zuschneiden:** Wählen Sie mit der rechten Maustaste einen Teil aus, dann **Strg+Umschalt+X**. Die Zahlen der Auswahl lassen sich in der Statusleiste auch eintippen.
- **Größe ändern… (Strg+Umschalt+R):** Breite und Höhe in Pixeln; **Seitenverhältnis beibehalten** ändert die andere Seite mit.
- **Drehen und spiegeln:** **R**, **L**, **H**, **V**. **Feindrehung… (Strg+U)** richtet einen schiefen Horizont gerade, in Schritten von einem Zehntelgrad; die Ecken werden abgeschnitten, transparent oder mit einer Farbe gefüllt.
- **Bild verbessern…** sieht sich das Bild an und korrigiert Licht, Kontrast, Dunst und Farben von selbst: **Natürlich**, **WOW** (wie eine Postkarte) oder **Dunkles Foto** (glättet auf Wunsch auch das Rauschen). Die Stärke ist einstellbar.
- **Text…** und **Wasserzeichen…** setzen einen Text oder ein Bild (zum Beispiel Ihr Logo als PNG) in eine Ecke, in die Mitte oder an eine beliebige Stelle: Schrift, Größe, Farbe, Deckkraft und Hintergrund. **Als Standard speichern** merkt sich alles für das nächste Mal und für die Stapelverarbeitung.
- **Filter:** Graustufen, Sepia, Negativ, dunkler, heller.
- **Weichzeichnen, Verpixeln und Schärfen** stehen im Register **Effekte** der Seitenleiste. Ist ein Teil ausgewählt, ändert sich nur dieser.
- **Zeichnen (D):** Pfeile, Linien, Rahmen, Ellipsen, Marker, Stift, Text, Sprechblasen, Nummern, ein deckender Balken zum Schwärzen, Radierer, Füllung und andere Bilder. Jedes Element lässt sich ändern, bis Sie **OK** drücken, und alle außer der Füllung lassen sich auch verschieben. Mit dem **runden Griff** über dem ausgewählten Element drehen Sie es (**Umschalt**: in Schritten von 15 Grad), oder Sie geben den Winkel ein; das gilt auch für Pfeile, Bilder und Text. Ein Bild fügen Sie mit der Schaltfläche, mit **Strg+V** oder durch Hineinziehen einer Datei ein.
- **Sprechblase:** Drücken Sie auf die Stelle, um die es geht, ziehen Sie die Blase von dort weg und tippen Sie den Text. Ein langer Text wird von selbst umbrochen. Verschieben Sie das Feld, bleibt die Spitze an ihrem Platz; sie hat einen eigenen Griff. Ohne **Gefüllt** ist die Blase weiß mit farbigem Rand.
- **Radierer:** macht das Bild und das bisher Gezeichnete transparent. JPEG kennt keine Transparenz: Dort erscheint die Hintergrundfarbe, die für das Speichern eingestellt ist.
- **Füllen:** Klicken Sie in eine Fläche, und der zusammenhängende Teil mit ähnlicher Farbe bekommt die gewählte Farbe. Wie ähnlich sie sein muss, stellen Sie mit **Toleranz** ein; eine schon gefüllte Fläche folgt dem Regler.
- **Anpassen (T):** Licht, Kontrast, Farben, Tonwerte und Kurven. **Bild → Bild verbessern…** macht es von selbst.
- **Dokument optimieren…** macht aus einer fotografierten Seite ein gerades Rechteck und auf Wunsch weißes Papier ohne Schatten. **Eine gewölbte oder zerknitterte Seite** (ein offenes Buch, ein zerknitterter Beleg): Die Schaltfläche **Gewölbte Seite glätten (KI)** im selben Bereich macht die ganze Seite flach. Das Modell laden Sie einmal (32 MB, **Bild → KI → Modelle…**). Danach können Sie mit den Ecken den Rand abschneiden und weißes Papier wählen. **Abbrechen** nimmt auch das Glätten zurück. Am besten klappt es, wenn alle vier Ränder der Seite im Bild sind.
- **Beschreibung, Stichwörter, Bewertung:** **Bearbeiten** auf der Karte „Beschreibung“ der Eigenschaften (**Alt+Enter**). Alles wird in die Datei selbst geschrieben (JPEG, PNG, WebP, TIFF), so sehen es auch andere Programme; das Bild ändert sich nicht. Unter Linux bekommt es auch Dolphin. Stichwörter, die ein KI-Programm gefunden hat, haben eine andere Farbe.
- **Was ein KI-Programm gefunden hat:** Die Karte „Beschreibung“ zeigt auch, was zum Beispiel photo-describe in das Bild geschrieben hat: eine zweite Sprache, den Namen des Ortes und ob das Bild zu einer Serie gehört. Mit **Einstellungen → Ansicht → Auch die Datenbank von photo-describe nutzen** ergänzt eine eigene Karte, was nur in der Datenbank dieses Skripts steht (der Text im Bild, die Art des Bildes, ähnliche Bilder). Was im Bild selbst steht, zählt immer zuerst, und die Datenbank wird nur gelesen.
- **Die Daten eines Fotos (EXIF):** **Bearbeiten** in der Karte „Details“, an derselben Stelle. Ändern lassen sich Aufnahmezeit, Ort, Kamera, Objektiv, Belichtungszeit, Kommentar und alle anderen Texte und Zahlen. Ging die Uhr der Kamera falsch, verschieben **−1 Stunde** und **+1 Stunde** die Zeit. Für den Ort können Sie eine Position oder die Adresse einer Kartenseite einfügen. **Ort entfernen** und **Alle Daten entfernen** fragen vorher, denn sie lassen sich nicht rückgängig machen. Das geht bei JPEG-, PNG-, WebP- und TIFF-Dateien; das Bild selbst ändert sich nicht.
- **RAW entwickeln…**, das Entfernen roter Augen, **Text…**, **Wasserzeichen…** und die Filter finden Sie im Menü **Bild**.
- **Rote Augen entfernen…** (Menü **Bild**): Klicken Sie auf die rote Pupille, oder drücken Sie **Automatisch (KI)**. Dann werden Gesichter gesucht und nur die roten Augen darin korrigiert. Jedes Auge lässt sich einzeln rückgängig machen. Die Schaltfläche braucht ein kleines Modell (0,2 MB), das Sie unter **Einstellungen → KI-Bildwerkzeuge** herunterladen können. Das Bild verlässt Ihren Computer nicht.
- **Selektiver Fokus…** macht den Hintergrund unscharf und lässt einen Teil scharf, wie ein lichtstarkes Objektiv. Wählen Sie mit der rechten Maustaste aus, was scharf bleiben soll; mit einer Ellipse oder einer Freihandform sieht es am besten aus. Ohne Auswahl bleibt die Bildmitte scharf. **Weicher Übergang** legt fest, wie langsam das Scharfe ins Unscharfe übergeht. Die Schaltfläche **Motiv auswählen (KI)** zieht die Linie um das, worum es im Bild geht, von selbst.
- **Beim Zeichnen** lassen sich auch Licht, Farben und Effekte der Seitenleiste benutzen. Um einen Teil für einen Effekt auszuwählen, ziehen Sie mit **Umschalt** und der rechten Maustaste oder drücken Sie im Zeichenfeld auf **Bereich auswählen**.

![Selektiver Fokus: Nur der ausgewählte Teil bleibt scharf](pictures/focus-de.webp)

**Speichern:** **Strg+S** überschreibt die Datei nach einer Rückfrage, **Strg+Umschalt+S** legt eine neue an, an einem anderen Ort oder in einem anderen Format. Bevor ungespeicherte Änderungen verloren gehen, fragt das Programm nach. Kameradaten, Beschreibung und Farbprofil bleiben erhalten. Bei **Speichern unter** kann es jedes Mal nach der Qualität fragen oder immer die Werte aus **Einstellungen → Speichern** nehmen.

Der Menüpunkt, das Symbol oder die Taste, mit der Sie ein Bearbeitungsfeld geöffnet haben, schließt es auch wieder, solange Sie nichts geändert haben.

![Licht und Farben in der Seitenleiste](pictures/adjust-de.webp)

![Beschreibung, Stichwörter und Bewertung bearbeiten](pictures/notes-de.webp)

JPEG-Dateien, die nur gedreht, gespiegelt oder zugeschnitten wurden, werden ohne Qualitätsverlust gespeichert. Um Passwörter oder Namen zu verbergen, nehmen Sie den deckenden Balken und nicht Weichzeichnen oder Verpixeln: Beides lässt sich manchmal zurückrechnen.

## Animationen, Dokumente und RAW

Animationen (GIF, WebP, APNG) laufen von selbst. Die **Leertaste** hält sie an, **,** und **.** gehen Bild für Bild weiter. Bewegt sich die Maus über dem Bild, erscheint an dessen unterem Rand eine Linie: Mit dem runden Knopf kommen Sie zu jedem Einzelbild, vor und zurück. **Werkzeuge → Animation erstellen…** macht eine neue aus Bildern oder ändert eine vorhandene.

![Eine PDF-Datei, Seite für Seite](pictures/document-de.webp)

PDF- und DjVu-Dateien werden Seite für Seite gezeigt. Blättern Sie unten im Fenster oder mit **Umschalt + Mausrad**; **Strg+G** springt zu einer Seite. Das Mausrad allein geht wie überall zur nächsten Datei. Eine Seite kann als Bild gespeichert oder gedruckt werden.

**Der Text eines Dokuments:** **Bearbeiten → Text der Seite…** und **Text des ganzen Dokuments…** zeigen den Text in einem Fenster, dort können Sie ihn kopieren oder speichern. Hat eine Seite keinen eigenen Text (ein Scan), lesen ihn die **KI-Bildwerkzeuge** aus dem Bild; dafür brauchen sie das Modell „Text auslesen“.

**Texte, Office-Dateien, E-Books:** Die Erweiterung **Textdokumente** laden Sie mit einer Schaltfläche: **Einstellungen → Erweiterungen**. Sie zeigt:

- Word, Excel, PowerPoint (auch die alten), OpenDocument (LibreOffice), RTF
- EPUB, FB2 und MOBI ohne Kopierschutz
- HTML, Markdown, CSV, TXT, XML, JSON, INI, YAML, TOML

Das ist für einen schnellen Blick gedacht: Text, Tabellen und Bilder sind zu sehen, die Aufteilung kann aber vom Original abweichen, auch die der PowerPoint-Folien. Von einer langen Tabelle sehen Sie die ersten 20.000 Zeilen. Nichts in den Dateien wird ausgeführt, und nichts wird aus dem Internet geladen.

TXT, HTML, XML und die anderen einfachen Texte werden beim Blättern ausgelassen, damit sie nicht zwischen den Bildern stehen. Unter **Einstellungen → Dateitypen → Dokumente** schalten Sie sie einzeln ein. Eine Datei, die Sie direkt öffnen, wird immer gezeigt.

RAW-Fotos (CR2, CR3, NEF, ARW, RAF, ORF, RW2, DNG) erscheinen sofort und lassen sich im Menü **Bild** entwickeln.

### Eine Animation erstellen

![Das Fenster für Animationen](pictures/animation-de.webp)

**Werkzeuge → Animation erstellen…** macht eine aus einzelnen Bildern; **Ansicht → Animation → Animation bearbeiten…** öffnet die gerade gezeigte.

1. Fügen Sie Bilder mit den Schaltflächen oben hinzu oder ziehen Sie sie in das Fenster. Eine fertige Animation wird in ihre Einzelbilder zerlegt.
2. Bringen Sie sie in die richtige Reihenfolge. Ausgewählte Bilder lassen sich verdoppeln, entfernen, umkehren (**Rückwärts**) oder **Hin und zurück** abspielen.
3. Legen Sie die **Zeit pro Bild** fest, für alle oder nur für die ausgewählten, und wie oft die Animation wiederholt wird.
4. Wenn Sie möchten: drehen, spiegeln, eine größte Breite und Höhe, oder alle Bilder auf den Teil zuschneiden, den Sie mit der Maus aufziehen.
5. Wählen Sie das Format: **GIF** lässt sich überall öffnen, hat aber nur 256 Farben pro Bild, **APNG** hat alle Farben und ist größer, **WebP** ergibt die kleinste Datei. Das Fenster zeigt, wie groß die Datei ungefähr wird.

**Bilder einzeln speichern…** geht den umgekehrten Weg: Jedes Einzelbild wird eine eigene Datei.

## Videos

Videos (MP4, MKV, WebM, MOV, AVI und andere) liegen zwischen den Bildern eines Ordners. Die Erweiterung **Videoplayer** spielt sie ab. Sie gehört zum Programm und benutzt **mpv** aus Ihrem System. Ohne die Erweiterung oder ohne mpv werden Videos beim Blättern ausgelassen, alles andere bleibt, wie es ist. Unter **Einstellungen → Status** sehen Sie, ob beides da ist und wie Sie mpv bekommen. Eine Schaltfläche installiert es dort (Linux) oder lädt es herunter (Windows, 55 MB). Unter **Einstellungen → Erweiterungen** schalten Sie die Erweiterung aus.

Fedora lässt einige Videoarten weg, darunter HEVC, das viele Handys aufnehmen. Das Programm sagt es dann, und eine Schaltfläche ergänzt sie aus der Paketquelle RPM Fusion.

- Wenn Sie zu einem Video blättern, sehen Sie sofort ein Standbild. Bleiben Sie eine Sekunde dort, läuft das Video schnell und ohne Ton durch: 30 Stellen, vier pro Sekunde. Ein Video bis 10 Sekunden wird einfach abgespielt. Abschalten können Sie das unter **Einstellungen → Dateitypen**.
- Die **Leertaste** oder ein Klick auf das Video spielt es von Anfang an mit Ton ab. Noch einmal **Leertaste** oder Klick: Pause. Am Ende springt es an den Anfang zurück. Mit der Linie am unteren Bildrand springen Sie an jede Stelle, das Quadrat führt zurück zum Anfang.
- **↑** und **↓** springen 5 Sekunden vor oder zurück (mit **Umschalt** eine Minute). **Umschalt** mit **←**, **→** oder dem Mausrad springt 10 Sekunden, **Strg** damit eine Minute. **,** und **.** gehen einzelne Bilder weiter, **M** schaltet den Ton aus und ein. **←**, **→** und das Mausrad allein gehen wie immer zur nächsten Datei.
- Die **rechte Maustaste** öffnet das Menü des Videos: Wiedergabe, Stopp, Tonspur, Untertitel, dieses Einzelbild in einem neuen Fenster, Öffnen mit einem anderen Programm.
- Die **Kamera** öffnet das gezeigte Einzelbild als Bild, mit allem, was Sie mit einem Bild machen können. Der Knopf daneben öffnet es **in einem neuen Fenster**: Das Video bleibt an seiner Stelle, und Sie können das nächste Einzelbild holen. **Strg+C** kopiert das Einzelbild, **Speichern unter** speichert es.

## Bilder verbessern mit KI

**Bild → KI** arbeitet mit kleinen neuronalen Netzen: Sie vergrößern und ergänzen dabei fehlende Einzelheiten, entfernen den Hintergrund, nehmen ein Objekt aus dem Bild, säubern ein verrauschtes Bild oder lesen den Text darin. Alles geschieht auf Ihrem Computer, das Bild wird nirgendwohin gesendet.

1. Öffnen Sie **Bild → KI → Modelle…** und drücken Sie auf **Laden**. Von selbst lädt das Programm nichts. Mit dem ersten Modell kommt auch die Laufzeit (etwa 20 MB).
2. Das Menü zeigt danach, was dieses Modell kann.

- **Vergrößern, schnell** (5 MB): bald fertig, aber feine Teile (Gras, Blätter, ferne Häuser) werden etwas glatt.
- **Vergrößern, detailreich** (67 MB): Auch die bleiben schön, es dauert aber viel länger. Ohne Grafikkarte kann ein großes Foto viele Minuten dauern; über dem Bild steht, wie lange es noch dauert, und **Esc** hält es an.
- **2×** und **4×**: Breite und Höhe werden so viele Male größer. Das Ergebnis ist ein Schritt, **Strg+Z** nimmt ihn zurück.
- Das Modell **erfindet** die Einzelheiten. Für ein schönes Bild ist das gut, aber aus einem unlesbaren Kennzeichen oder einem winzigen Gesicht wird kein echtes.
- **Hintergrund entfernen** (123 MB): Nur das bleibt, worum es im Bild geht, der Rest wird durchsichtig. Am besten gelingt es bei klaren Fotos (ein Gegenstand, ein Mensch, ein Auto); hat der Hintergrund dieselbe Farbe wie der Gegenstand, kann es Fehler machen. Speichern Sie als PNG oder WebP, ein JPEG kann nicht durchsichtig sein. Ohne Grafikkarte braucht es etwa 4,5 GB freien Speicher.
- **Motiv auswählen** (dasselbe Modell): Die Auswahl folgt genau dem Umriss des Gegenstands und lässt seine Löcher aus. Danach können Sie alles damit tun: selektiver Fokus, Weichzeichnen, Zuschneiden, Kopieren. Sind mehrere Dinge im Bild, ziehen Sie zuerst ein Rechteck um das gewünschte. Auch das Feld **Effekte** hat eine Schaltfläche dafür.
- **Objekt entfernen** (208 MB): Unten öffnet sich ein Feld. Übermalen Sie das Objekt mit der linken Maustaste oder ziehen Sie eine Linie darum, dann drücken Sie **Enter**. Das Programm errät, was dahinter sein könnte. Übermalen Sie auch den Schatten. Das Feld bleibt für das nächste offen; **Strg+Z** nimmt zuerst die Markierung zurück, dann das Entfernen. Die rechte Maustaste bewegt das Bild, das Mausrad zoomt. Kleinere Objekte verschwinden spurlos, bei einem sehr großen kann der neue Teil etwas unscharf sein.
- **Rauschen und JPEG-Fehler** (77 MB): entfernt das Korn von Fotos aus der Dunkelheit und die Klötzchen stark komprimierter JPEG-Dateien. **Sanft** lässt ein wenig Korn stehen, das wirkt natürlicher. Wenn Sie vorher mit der rechten Maustaste **einen Teil auswählen**, wird nur dieser gesäubert, und es geht viel schneller: Ohne Grafikkarte dauert ein großes Foto mehrere Minuten.
- **Text auslesen** (82 MB): findet und liest den Text im Bild, auch schräg oder senkrecht, und zeigt ihn in einem Fenster, aus dem Sie ihn kopieren können. Spalten kommen nacheinander, Tabellen Zeile für Zeile. Mit einer Auswahl wird nur dieser Teil gelesen. Gedacht für Sprachen mit lateinischen Buchstaben, nicht für Handschrift; wichtige Zahlen sollten Sie immer prüfen.
- Mit einer passenden Grafikkarte rechnet es dort, sonst auf dem Prozessor. Am Ende steht in der Statusleiste, womit. Auf der Seite **Einstellungen → Erweiterungen → KI-Bildwerkzeuge** können Sie den Prozessor wählen und den **Ordner der Modelle** ändern. Üblich ist `models` bei den Daten des Programms (**Einstellungen → Speicherorte**). Liegen die Daten neben dem Programm und nehmen Sie den ganzen Ordner auf einen anderen Computer mit, sind auch die Modelle dabei.

### Einen Teil ändern

![Vorher und nachher: ein Leuchtturm an der übermalten Stelle](pictures/change-de.webp)

**Bild → KI → Einen Teil ändern…** zeichnet etwas anderes, wo Sie das Bild übermalen: eine Kirche statt der Hütte, eine Katze auf die leere Bank. Übermalen Sie den Teil mit der linken Maustaste oder ziehen Sie eine Linie darum, schreiben Sie, was dort sein soll, und drücken Sie **Zeichnen**. **Nur was Sie übermalt haben, ändert sich**, alle anderen Bildpunkte bleiben gleich. Gefällt es Ihnen nicht, drücken Sie **Rückgängig** und versuchen Sie es noch einmal: Es zeichnet jedes Mal etwas anders. Mit einem englischen Text arbeiten die meisten Modelle genauer.

Dafür wird ein Programm gebraucht, in dem ein Zeichenmodell läuft: [Lemonade](https://lemonade-server.ai), der Server von [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp) oder [ComfyUI](https://github.com/Comfy-Org/ComfyUI), zum Beispiel mit dem Modell FLUX.2 klein 4B. **Automatic1111**, **Forge** und **SD.Next** gehen auch, wenn sie mit der Option `--api` gestartet werden.

**Am einfachsten:** der Knopf **Für mich einrichten…** unter **Einstellungen → Erweiterungen → KI-Bildbearbeitung**. Er zeigt, wie viel wohin geladen wird. Nach Ihrem Ja lädt er ComfyUI mit dem Modell, richtet es ein und startet es. Der Download lässt sich anhalten; der des Modells geht dort weiter, wo er war. Mit einem Knopf lässt es sich wieder entfernen.

Wenn Sie schon so ein Programm haben, starten Sie es, und wählen Sie an derselben Stelle das Modell. Unter **Startet mit** können Sie die Datei angeben, die es startet: Läuft es nicht, hat das Feld den Knopf **Starten**, und mit dem Häkchen startet es von selbst. Was das Programm gestartet hat, endet mit ihm. Das Textfeld lässt sich am oberen Rand größer ziehen; **Enter** beginnt eine neue Zeile, **Strg+Enter** zeichnet. Der Menüpunkt ist erst da, wenn ein Modell gewählt ist.

**Wenn Ihre KI-Programme ihre Modelle in einem gemeinsamen Ordner haben** (zum Beispiel `~/.ai/models`), findet das Programm ihn von selbst und legt seine Modelle auch dort ab: die von ComfyUI in `comfyui`, die eigenen in `exoimageviewer`. Was dort ist, wird nicht noch einmal geladen. Der Ordner lässt sich unter **Einstellungen → Erweiterungen** auf der Seite mit den KI-Modellen ändern oder abschalten. Läuft Ihr ComfyUI, hat aber kein Modell dafür, wird nur das Modell geladen.

ComfyUI braucht dafür drei Dateien im Ordner `models`: FLUX.2 klein (`diffusion_models`), den Textteil Qwen3 (`text_encoders`) und `flux2-vae` (`vae`). Einen Workflow müssen Sie nicht bauen, den schickt das Programm. Nichts verlässt Ihren Computer oder Ihr eigenes Netzwerk. Nur wenn Sie es erlauben (siehe „Modelle im Internet“), lässt sich OpenAI oder ein gleich funktionierender Dienst mit Ihrem eigenen Schlüssel nutzen; er bekommt die Umgebung dessen, was Sie übermalt haben.

### Titel, Beschreibung und Schlagwörter vom Sprachmodell

Wenn auf Ihrem Computer **Ollama**, **LM Studio** oder **Lemonade** mit einem Modell läuft, das Bilder versteht, schreibt es Titel, Beschreibung und Schlagwörter eines Bildes.

**Am einfachsten:** die Schaltfläche **Für mich einrichten…** unter **Einstellungen → Erweiterungen → KI-Assistent**. Sie zeigt, wie viel wohin geladen wird, und nach Ihrem Ja lädt sie Ollama mit einem Modell, das Bilder versteht (Qwen3.5), richtet es ein und startet es. Der Download lässt sich anhalten und geht später dort weiter. Dieses Ollama startet, wenn es gebraucht wird, endet zusammen mit dem Betrachter und lässt sich mit einer Schaltfläche wieder entfernen. Wenn Sie schon ein eigenes Ollama haben, wird dieses benutzt und nichts daran geändert. An derselben Stelle können Sie jedes andere Modell mit seinem Namen auf ollama.com laden.

1. Drücken Sie in der Karte **Beschreibung** der Seitenleiste auf **Mit KI beschreiben** (oder **Bild → KI → Beschreibung schreiben…**). Beim ersten Mal sucht das Programm den laufenden Server und wählt ein Modell.
2. Die Karte zeigt, wie weit es ist: laden, auf Englisch beschreiben, dann übersetzen, jeweils mit der Zeit. Aus früheren Läufen weiß es auch, wie lange das meist dauert. Sie können inzwischen andere Bilder ansehen, **Anhalten** beendet es jederzeit.
3. Der Text kommt in die Felder zum Bearbeiten. **Was Sie geschrieben haben, bleibt:** Der Text der KI erscheint darunter, mit **Tauschen** wechseln Sie. Verbessern Sie ihn und drücken Sie auf **Speichern**. Ohne Speichern kommt nichts in die Datei.

- **Wo läuft das Modell?** Ein Zeichen in der Karte zeigt es: grünes Haus = dieser Computer, blau = Ihr eigenes Netz. Eine orange Wolke = das Internet. So ein Modell wird nur benutzt, wenn Sie es in den Einstellungen erlauben, und das Zeichen steht schon auf der Schaltfläche, bevor etwas gesendet wird.
- **Einstellungen → Erweiterungen → KI-Assistent:** das Modell, das das Bild ansieht, und das zum Übersetzen, die Sprache, die Bildgröße und die Frage an das Modell. Ein größeres Bild gibt eine genauere Beschreibung, dauert aber länger.
- **Frage zum Bild:** **Frage…** in der Karte Beschreibung (oder **Bild → KI → Frage zum Bild…**). Schreiben Sie, was Sie wissen möchten, zum Beispiel „Was für ein Gebäude ist das?“. Die Antwort können Sie kopieren oder in die Beschreibung übernehmen.
- **Text übersetzen:** **Übersetzen** im Fenster mit dem ausgelesenen Text, aus einem Bild, einem PDF oder einem anderen Dokument. **Original** bringt den ausgelesenen Text zurück.
- **Ein sprechender Dateiname:** **Name von der KI** beim Umbenennen (**F2**). Hat das Bild einen Titel, wird zuerst dieser angeboten. Ist die Aufnahmezeit bekannt, steht der Tag voran, damit die Reihenfolge bleibt. Der Name ändert sich erst, wenn Sie auf **Umbenennen** drücken.
- Beschreibungen und Antworten können falsch sein. Lesen Sie sie, bevor Sie speichern.

### Modelle im Internet

Der Betrachter arbeitet mit Modellen auf Ihrem eigenen Computer, und **ohne Ihre Erlaubnis geht kein Bild ins Internet**: Wählen Sie dafür auf der Seite des KI-Assistenten oder der KI-Bildbearbeitung bei „Wohin das Bild darf“ „Auch ins Internet“. Nur ein Teil des Programms kann dorthin, die Erweiterung **Cloud-Dienste**. Wenn Sie sie unter **Einstellungen → Erweiterungen** ausschalten, kann gar nichts gesendet werden.

- **OpenAI mit Schlüssel:** Geben Sie den API-Schlüssel ein, den Sie dort bekommen haben. Jedes Bild kostet Geld. Beschreibt, antwortet, liest Dokumente und ändert einen Teil des Bildes.
- **Ihr ChatGPT-Abo** (Plus oder Pro): Wählen Sie in der Liste **ChatGPT** und drücken Sie **Weiter mit ChatGPT**. In Ihrem Browser öffnet sich die Seite von OpenAI, dort melden Sie sich an und erlauben es; Ihr Passwort sieht das Programm nie. Weitere Kosten entstehen nicht, die Fragen zählen zum Limit Ihres Abos. **Nutzung verwalten** zeigt den Verbrauch, **Abmelden** nimmt die Erlaubnis zurück. Das Abo beschreibt und antwortet, zeichnen kann es nicht. Für welche Abos und Länder das gilt, entscheidet OpenAI.
- **Ein anderer Dienst,** der wie OpenAI spricht: seine Adresse bei „Andere Adresse“, beginnend mit `https://`, und der Schlüssel.

Schlüssel und Anmeldung liegen im Passwortspeicher des Systems (KDE Wallet, Windows-Anmeldeinformationsverwaltung, macOS-Schlüsselbund), nicht in einer Datei. Eine orange Wolke kennzeichnet alles, was Ihren Computer verlassen würde, noch vor dem Senden.

### Dokumente und Bildschirmfotos

Bei einem offenen Dokument steht im Menü **Bild → KI** der Punkt **Dokument: Zusammenfassung, Frage, Tabelle…**. Er funktioniert mit PDF, DjVu, Word- und Excel-Dateien, E-Books und Textdateien.

- **Zusammenfassung:** das Wichtigste in höchstens zehn Punkten, mit den Seitenzahlen.
- **Frage:** zum Beispiel „Wie lang ist die Kündigungsfrist?“. Steht es nicht im Dokument, wird das gesagt.
- **Angaben als Tabelle:** zum Beispiel Datum, Firma und Betrag einer Rechnung. Die Tabelle lässt sich kopieren oder als CSV-Datei speichern.

Ein langes Dokument liest das Modell in Teilen, das kann dauern; Sie können auch eine einzelne Seite wählen. Für gescannte Seiten wird auch das Modell zum Lesen von Text gebraucht. Ein Modell kann sich irren: Prüfen Sie Wichtiges auf der genannten Seite.

**Bildschirmfoto erklären** sagt, was das bedeutet, was Sie sehen, zum Beispiel eine Fehlermeldung. Wählen Sie vorher einen Teil aus, wird nur dieser angesehen.

## Verschlüsseln und verstecken

Unter **Werkzeuge → Verschlüsseln und verstecken** gibt es fünf Dinge. Alle laufen auf Ihrem Computer, und die Originale werden nie gelöscht oder überschrieben.

- **Dateien verschlüsseln…** Dateien oder ganze Ordner, mit einem Passwort. Jede Datei eines Ordners kann einzeln verschlüsselt werden (neben `Fotos` entsteht ein gleich aufgebauter Ordner `Fotos.age`), oder der ganze Ordner wird zu einer einzigen Datei (`Fotos.tar.gz.age`). Das Format ist [age](https://age-encryption.org); auch andere Programme können es öffnen.
- **Dateien entschlüsseln…** öffnet solche Dateien und Ordner wieder.
- **Verschlüsselte Bilder ansehen:** Einzeln verschlüsselte Bilder (`Foto.jpg.age`) lassen sich ohne vorheriges Entschlüsseln öffnen, wie alle anderen: per Doppelklick oder beim Blättern. Beim ersten fragt der Betrachter nach dem Passwort (auch eine Schlüsseldatei ist möglich) und probiert es bei den nächsten von selbst. Passwort und entschlüsseltes Bild sind **nur im Arbeitsspeicher**, nie auf der Festplatte, und nach dem Beenden weg; **Passwörter der Bilder vergessen** im Menü erledigt das früher. Im Streifen der Miniaturen steht nur ein Schloss, bis das Passwort passt; danach das Bild selbst, mit einem kleinen Schloss in der rechten oberen Ecke. Beschreibung, Kameradaten und das Bild selbst lassen sich wie gewohnt ändern: **Speichern** verschlüsselt die Datei wieder mit demselben Passwort, eine lesbare Fassung kommt nie an ihre Stelle. Nur **Speichern unter** erzeugt eine nicht verschlüsselte Kopie, das sagt auch der Titel des Dialogs. Jedes Bild braucht etwa eine Sekunde, weil die Prüfung des Passworts absichtlich langsam ist. (Bei knappem Speicher kann das System einen Teil davon in seine Auslagerungsdatei legen; das kann kein Programm verhindern. Dagegen schützt eine verschlüsselte Festplatte. Von dem, was Sie in die Zwischenablage kopieren oder drucken, kann auch das System eine Kopie behalten.)
- **Dateien in Bildern verstecken…** Die Datei kommt verschlüsselt und unbemerkt in ein oder mehrere Bilder. Bevor etwas geschrieben wird, sehen Sie, welches Bild wie viel bekommt. Große PNG- und WebP-Bilder nehmen am meisten auf, JPEG weniger. Waren mehrere Bilder nötig, **werden alle gebraucht**, um die Datei zurückzubekommen.
- **Versteckte Dateien suchen…** Geben Sie die Bilder oder den Ordner und das Passwort an, den Rest findet das Programm. Es findet auch, was mit dem Werkzeug `crypt-tool-stego` versteckt wurde.
- **Verborgene Daten aufspüren…** Ohne Passwort wird nachgesehen, ob in einer Datei etwas ist, das kein Bild braucht: ein Archiv hinter dem Ende, ein unbekannter Teil oder die Spuren einfacher Versteckprogramme in den untersten Bits. Einzelne Bits der Bildpunkte werden auch als Bild gezeigt. Was dieses Programm in den Bildpunkten versteckt, lässt sich so nicht bemerken.

![Verschlüsselte Bilder nach dem Passwort: Ein kleines grünes Schloss kennzeichnet sie](pictures/sealed-de.webp)

![Eine Datei wird in zwei Bildern versteckt](pictures/hide-de.webp)

Zusätzlich zum Passwort oder statt dessen können Sie eine **Schlüsseldatei** wählen: irgendeine Datei, von der sich kein einziges Byte ändern darf. **Mit einem vergessenen Passwort oder einer verlorenen Schlüsseldatei kann niemand die Datei öffnen.** Das Programm speichert das Passwort nicht.

Kopieren Sie ein Bild mit verstecktem Inhalt nur als Datei. Speichert ein Messenger oder ein Bildprogramm es neu, ist die versteckte Datei verloren. „Hinter dem Bild“ ist mehr Platz, aber wer sich den Aufbau der Datei ansieht, bemerkt, dass dort etwas ist.

## Drucken

![Das Druckfenster](pictures/print-de.webp)

**Strg+P** öffnet ein Fenster mit einer Vorschau des Papiers. Dort wählen Sie:

- **Größe:** Originalgröße, an das Papier angepasst, das ganze Blatt gefüllt oder eine eigene Größe in Zentimetern oder Zoll (Sie geben eine Seite ein, die andere folgt).
- **Position:** einer von neun Plätzen auf dem Papier. Füllt das Bild das Blatt, bestimmt die Position, welcher Teil erhalten bleibt.
- **Ränder**, Papier, Hoch- oder Querformat und die Anzahl der Exemplare. Der Rand, den der Drucker nicht erreicht, bleibt in jedem Fall frei.
- **Unter dem Bild:** Dateiname und Datum (Aufnahmedatum des Fotos, sonst das Datum der Datei).

**Drucken…** öffnet den Druckdialog des Systems, in dem Sie den Drucker wählen. **Schnelldruck** druckt sofort auf dem Standarddrucker.

## Stapelverarbeitung

![Viele Bilder auf einmal](pictures/batch-de.webp)

**B** (oder **Datei → Stapelverarbeitung…**) ändert viele Bilder auf einmal. Nehmen Sie Dateien oder Ordner in die Liste auf (auch durch Hineinziehen), wählen Sie in den Registern, was geschehen soll, und klicken Sie auf **Starten…**. Bevor etwas geschrieben wird, sagt das Programm, was es tun wird, und es lässt sich jederzeit anhalten. **Die Originale bleiben, wie sie sind**, wenn Sie nichts anderes wählen.

### Was sie kann

Haken Sie die Schritte an, die Sie brauchen. Sie laufen von oben nach unten ab; durch Ziehen ändern Sie die Reihenfolge.

| Schritt | Wirkung |
|---|---|
| **Ausrichtung korrigieren** | dreht das Bild, wie es die Kamera vermerkt hat; JPEG verlustfrei |
| **Drehen / spiegeln** | um 90, 180 oder 270 Grad, horizontal, vertikal; JPEG verlustfrei |
| **Ränder abschneiden** | entfernt einfarbige Ränder, zum Beispiel von Scans, oder schwarze Balken |
| **Auf ein Format zuschneiden** | auf ein Seitenverhältnis wie 3:2 oder 16:9 oder auf eine Größe in Pixeln; Sie wählen, welcher Teil bleibt |
| **Größe ändern** | Breite, Höhe, ein Rahmen oder Prozent; **Nur verkleinern** lässt kleine Bilder in Ruhe |
| **Rauschen verringern** | nur so viel, wie das Bild rauscht, Kanten bleiben |
| **Bild verbessern** | Licht, Kontrast, Dunst und Farben: **Natürlich**, **WOW** oder **Dunkles Foto** |
| **Auto-Kontrast / -Tonwerte** | das Dunkelste wird schwarz, das Hellste weiß; „Tonwerte“ entfernt auch einen Farbstich |
| **Licht und Farben** | Helligkeit, Kontrast, Gamma, Sättigung, Farbton, Rot, Grün, Blau |
| **Grau, Sepia, Negativ** | |
| **Weichzeichnen**, **Schärfen** | Schärfen wirkt am besten nach dem Verkleinern |
| **Transparente Stellen füllen** | mit einer Farbe |
| **Leinwandgröße** | fügt Platz um das Bild hinzu, nichts wird abgeschnitten |
| **Rahmen** | in wählbarer Farbe und Breite |
| **Wasserzeichen** | das unter **Bild → Wasserzeichen…** gespeicherte |

**Metadaten:** beibehalten, nur den Standort entfernen oder alles außer dem Farbprofil. Der Standort verschwindet auch aus den XMP-Daten und aus Videos und zweiten Bildern, die in der Datei stecken. Urheber und Copyright lassen sich in jede Datei schreiben, und das Dateidatum kann der Tag der Aufnahme werden.

### Neue Namen

**Dateien umbenennen** bildet den neuen Namen nach einem Muster. Die Liste zeigt jeden neuen Namen sofort und markiert rot, was nicht geht.

| Im Muster | Wird zu |
|---|---|
| `$F`, `$E` | der alte Name, die Endung |
| `$Y`, `$y`, `$M`, `$D` | Jahr (2026, 26), Monat, Tag |
| `$H`, `$m`, `$S` | Stunde, Minute, Sekunde |
| `$w`, `$h` | Breite, Höhe |
| `###` | ein Zähler, so viele Stellen wie Zeichen; Beginn und Schrittweite sind wählbar |
| `$$` | das Zeichen $ |

Aus `$Y-$M-$D_###` wird `2026-07-14_001.jpg`. Das Datum ist das der Aufnahme, sonst das der Datei. Auch ein Text in den alten Namen lässt sich ersetzen.

### Wohin die neuen Dateien kommen

In einen Ordner `exo-batch` neben jedem Bild, in einen Ordner Ihrer Wahl oder an die Stelle der Originale. Dabei können Sie die Bilder auch umwandeln (in JPEG, PNG, WebP, BMP oder TIFF), die Qualität wählen und die Druckauflösung (DPI) eintragen. Ist ein Name belegt, fragt das Programm nach, hängt eine Nummer an, überspringt die Datei oder überschreibt sie. Ein Bild der Liste wird nie von einem anderen überschrieben.

### Rezepte

**Speichern unter…** legt alle Einstellungen des Fensters unter einem Namen ab. Wählen Sie ihn beim nächsten Mal in der Liste oder verwenden Sie ihn in der Befehlszeile:

```
exoimageviewer --no-gui --batch-recipe "Fürs Web 1920" ~/Bilder/urlaub
```

## Bildschirmfotos

![Die Einstellungen der Bildschirmfotos](pictures/screenshot-de.webp)

**Werkzeuge → Bildschirmfoto** nimmt alle Monitore, einen Monitor, das aktive Fenster (mit oder ohne Rahmen), einen Bereich oder ein festes Rechteck auf. Unter **Einstellungen → Bildschirmfoto** legen Sie fest, was danach geschieht: hier zeigen, kopieren, speichern. Der Dateityp ist PNG, JPEG oder WebP. Der Mauszeiger kann mit auf das Bild, und das Programm kann vorher einige Sekunden warten (im Menü einschalten). Unter Linux legt „Aufgenommen von“ fest, wer das Bild macht: das Programm selbst über KWin (KDE), Spectacle, das Portal des Desktops oder ein Programm Ihrer Wahl.

**Bereitschaft neben der Uhr:** Das Fenster verschwindet, und neben der Uhr bleibt ein Symbol. Jeder Druck auf die Tasten (**Strg+Druck**, wenn nicht geändert) speichert ein Bild. Unter **Einstellungen → Bereitschaft** kann jede Art von Bildschirmfoto eigene Tasten bekommen. Dafür sind „In eine Datei speichern“, ein Ordner und ein Dateiname nötig. Ein Klick auf das Symbol holt das Fenster zurück und beendet die Bereitschaft.

**Festes Rechteck:** immer derselbe Teil des Bildschirms. Nehmen Sie alle Monitore auf, wählen Sie den Teil mit der rechten Maustaste aus, dann **Einstellungen → Bildschirmfoto → Aus der Auswahl**.

**Zeitgesteuerte Serie…** nimmt alle paar Sekunden ein Bild auf. Mit Tasten unter **Einstellungen → Bereitschaft** startet der erste Druck die Serie, der nächste hält sie an.

## Dateien, andere Programme, kleine Helfer

- **Lieblingsordner:** zehn Ordner unter **Einstellungen → Lieblingsordner**. **Strg+1 … Strg+0** kopiert das Bild dorthin, **Alt+1 … Alt+0** verschiebt es. So lässt sich ein ganzer Ordner allein mit der Tastatur sortieren.
- **Umbenennen (F2)**, **In den Papierkorb verschieben (Entf)**. Am Papierkorb vorbei wird nichts gelöscht.
- **Öffnen mit** und **In anderem Programm bearbeiten (Strg+E):** Die Liste steht unter **Einstellungen → Programme**, zu jedem Programm die Dateitypen, für die es gedacht ist. Ändert das andere Programm das Bild, wird es von selbst neu gelesen.
- **Zwischenablage:** **Strg+C** kopiert das Bild oder den ausgewählten Teil. **Strg+V** zeigt ein Bild aus der Zwischenablage; danach können Sie es ändern und speichern.
- **Farbpipette** (Menü **Werkzeuge**): zeigt die Farbe unter der Maus; ein Klick hält sie fest, damit Sie sie kopieren können.
- **Als Hintergrundbild festlegen** (Menü **Bild**): füllend, eingepasst, gestreckt, in der Mitte oder gekachelt.
- **Auf der Karte zeigen**, **GPS-Position kopieren** (Menü **Bild**): für Fotos, die ihren Aufnahmeort kennen. Die Karte öffnet sich in Ihrem Browser.
- **Ordner im Bildbrowser öffnen (Strg+Umschalt+B):** springt im [ExoImageBrowser](https://github.com/JoeSz/ExoImageBrowser) zum selben Bild oder öffnet den Ordner in einem anderen Programm Ihrer Wahl.

## Die Einstellungen, Seite für Seite

![Die Einstellungen](pictures/general-de.webp)

**Strg+,** öffnet sie. Was Sie wählen, gilt ab **OK**; nur ein Skin und seine Farben sind sofort zu sehen. Das Suchfeld links oben findet eine Seite oder eine einzelne Einstellung über ihren Namen.

| Seite | Was Sie dort finden |
|---|---|
| **Allgemein** | Sprache, Reihenfolge der Bilder, was das Mausrad tut, Speicher für das Vorladen, der Bildbrowser, nach dem letzten Bild von vorn, ob **Esc** beendet, Größe der Schrift, das Symbol neben der Uhr, mehrere Fenster gleichzeitig |
| **Ansicht** | ob sich das Fenster dem Bild anpasst, die Farbe um das Bild, transparente Bereiche, exakte Farben, Breite der Lupe, welche Leisten zu sehen sind, was auf dem Bild steht, die Datenbank von photo-describe |
| **Darstellung** | hell, dunkel oder wie das System, das Aussehen von Schaltflächen und Listen, durchscheinende Menüs, der Skin |
| **Werkzeugleiste** | welche Schaltflächen zu sehen sind und in welcher Reihenfolge, eigene Schaltflächen |
| **Dateitypen** | welche Typen beim Blättern erscheinen, weitere Endungen, der schnelle Durchlauf bei Videos |
| **Programme** | die Programme für **Öffnen mit** und **Strg+E**, jedes mit seinen Dateitypen |
| **Speichern** | Qualität von JPEG und WebP, Komprimierung von PNG, ob **Speichern unter** danach fragt |
| **Bildschirmfoto** | wer es aufnimmt, was danach geschieht, Mauszeiger, Wartezeit, Dateityp, Ordner und Name, das feste Rechteck, der Ordner der Serie |
| **Bereitschaft** | die Tasten für jede Art von Bildschirmfoto |
| **Lieblingsordner** | die zehn Ordner für **Strg** und **Alt** mit einer Zahl |
| **System** | Startmenü und „Öffnen mit“, und in welcher Datei die Einstellungen stehen |
| **Erweiterungen** | hier schalten Sie sie ein und aus; darunter hat jede Erweiterung, bei der es etwas einzustellen gibt, eine eigene Seite. Bei denen der KI steht dort auch, wo sie arbeiten: „(lokal)“, oder „(Internet)“, wenn Sie dort ein Modell gewählt haben |
| **Speicherorte** | wo die Einstellungen und die Daten des Programms liegen |
| **Status** | was das Programm vom System benutzt, ob es vorhanden ist und wie Sie es bekommen |

**Das Symbol neben der Uhr** ist zuerst ausgeschaltet. Schalten Sie es unter **Einstellungen → Allgemein** ein, und das Programm bleibt dort, wenn Sie sein Fenster schließen: Das nächste Bild öffnet sich schneller. Dann gibt es immer ein Fenster, auch ein neues Bild öffnet sich darin. Ein Klick auf das Symbol holt das Fenster zurück, **Beenden** in seinem Menü oder **Strg+Q** beendet das Programm. Beim Schließen des Fensters werden die Passwörter verschlüsselter Bilder vergessen. Das Symbol kann einfarbig sein und zur Taskleiste passen, immer hell, immer dunkel oder farbig. Manche Desktops (GNOME) brauchen für solche Symbole eine Erweiterung; ohne sie endet das Programm mit seinem Fenster.

Ohne das Symbol entscheidet **Mehrere Fenster gleichzeitig**: Eingeschaltet öffnet jeder Start ein eigenes Fenster, ausgeschaltet öffnet sich ein neues Bild im vorhandenen Fenster.

**Wo das Programm seine Sachen aufbewahrt:** in zwei Ordnern, die Sie unter **Einstellungen → Speicherorte** wählen. In einem liegen die Einstellungen (mit eigenen Symbolen, Erweiterungen und Skins), im anderen die Daten (geladene Modelle, Ollama, mpv). Jeder kann neben dem Programm in `exo-data` liegen, in Ihrem eigenen Ordner für Programme oder an einem beliebigen anderen Ort. Ändern Sie einen Ort, fragt das Programm, ob das Vorhandene mitkommen soll, und wechselt beim nächsten Start. Die alten Dateien bleiben, bis Sie sie auf dieser Seite löschen.

- **Aus einer älteren Version** kommt beim ersten Start alles von selbst mit. Schließen Sie vorher alle Fenster der alten Version. Ist noch eines offen, bleibt alles am alten Ort und wird beim nächsten Start verschoben.
- **Eine ältere Version** findet die Modelle danach nicht mehr und startet mit den früheren Einstellungen.
- **Modelle in einem gemeinsamen Ordner** (`~/.ai`) werden nicht angerührt, und ComfyUI bleibt immer, wo es ist: Nach einem Umzug würde es nicht mehr starten.

![Die Schaltflächen der Werkzeugleiste auswählen](pictures/toolbar-de.webp)

![Die Erweiterungen](pictures/plugins-de.webp)

## Befehlszeile

`exoimageviewer DATEI` öffnet ein Bild, `exoimageviewer ORDNER` das erste Bild eines Ordners.

| Befehl | Wirkung |
|---|---|
| `exoimageviewer --screenshot all` | Bildschirmfoto aller Monitore, im Fenster gezeigt |
| `exoimageviewer --screenshot window --no-gui -o foto.png` | speichert das aktive Fenster, ohne ein eigenes zu öffnen |
| `exoimageviewer --screenshot rect --rect 0,0,800,600 --pointer` | ein festes Rechteck, mit dem Mauszeiger |
| `exoimageviewer --screenshot all --series` | noch ein nummeriertes Bild im Ordner des Tages |
| `exoimageviewer --standby` | startet neben der Uhr |
| `exoimageviewer --no-gui --batch *.jpg --batch-resize 1920 --output-dir klein` | verkleinert Bilder |
| `exoimageviewer --help` | alle Schalter |

### Bildschirmfotos in der Befehlszeile

| Schalter | Wirkung |
|---|---|
| `--screenshot ART` | `all` (alle Monitore), `monitor`, `window` (Fenster), `content` (das Fenster ohne Rahmen), `region` (Bereich) oder `rect` (Rechteck) |
| `--rect X,Y,BREITE,HÖHE` | das Rechteck für `rect`; sonst das aus den Einstellungen |
| `--delay SEKUNDEN` | wartet vorher |
| `--pointer` | der Mauszeiger ist auf dem Bild |
| `--no-gui`, `-o DATEI` | speichert ohne Fenster: `.png`, `.jpg` oder `.webp` |
| `--series` | die nächste Nummer im Ordner der Serie; gut für eine Tastenkombination des Desktops |
| `--interval SEKUNDEN`, `--count N` | zu `--series`: alle so viele Sekunden ein Bild, so oft |

### Stapelverarbeitung in der Befehlszeile

Immer mit `--no-gui`. **Probieren Sie es zuerst mit `--dry-run`:** Dann wird nur gezeigt, was geschrieben würde.

| Schalter | Wirkung |
|---|---|
| `--batch DATEI ORDNER …` | diese Bilder und alle in diesen Ordnern |
| `--batch-recipe NAME DATEI ORDNER …` | mit einem gespeicherten Rezept; weitere Schalter stehen davor |
| `--batch-recursive` | auch die Unterordner |
| `--batch-fix-orientation` | dreht die Bilder, wie es die Kamera vermerkt hat |
| `--batch-rotate 90`, `180`, `270`, `flip-h`, `flip-v` | dreht oder spiegelt |
| `--batch-resize GRÖSSE` | `1920` (Breite), `x1080` (Höhe), `1920x1080` (passt hinein), `50%` |
| `--batch-only-shrink`, `--batch-stretch` | nie größer; genau diese Größe, auch wenn es verzerrt |
| `--batch-enhance natural`, `wow`, `dark` | verbessert das Bild; `--batch-enhance-strength 80` in Prozent |
| `--batch-watermark` | das gespeicherte Wasserzeichen |
| `--batch-format FORMAT` | wandelt um in `jpg`, `png`, `webp`, `bmp` oder `tiff` |
| `--batch-quality 90`, `--batch-webp-lossless`, `--batch-png fast`, `default`, `best` | wie gespeichert wird |
| `--batch-remove-gps`, `--batch-remove-metadata` | entfernt den Standort oder alle Daten außer dem Farbprofil |
| `--batch-artist NAME`, `--batch-copyright TEXT` | schreibt sie in die Dateien |
| `--batch-file-time` | die Datei bekommt das Datum der Aufnahme |
| `--batch-name 'MUSTER'` | neue Namen, siehe [Neue Namen](#neue-namen); wegen des `$` in einfachen Anführungszeichen |
| `--batch-counter-start N`, `--batch-counter-step N` | für `###` |
| `--batch-file-date` | das Datum im Namen ist das der Datei |
| `--batch-replace VON NACH` | ersetzt einen Text in den Namen |
| `--output-dir ORDNER` | wohin die neuen Dateien kommen; sonst `exo-batch` neben jedem Bild |
| `--overwrite-originals`, `--trash-originals` | ersetzt die Originale oder legt sie in den Papierkorb, sobald die neue Datei da ist |
| `--on-conflict stop`, `number`, `skip`, `overwrite` | wenn ein Name belegt ist |
| `--dry-run` | zeigt nur, was geschrieben würde |

```
exoimageviewer --no-gui --batch ~/Bilder/urlaub --batch-recursive --batch-resize 1920x1080 --batch-only-shrink \
  --batch-format webp --batch-remove-gps --batch-name '$Y-$M-$D_###' --output-dir ~/web --dry-run
```

`--integrate` und `--remove-integration` (Linux) nehmen das Programm in das Startmenü auf und wieder heraus.

## Fragen und Antworten

### Welche Dateien öffnet das Programm?

JPEG, PNG, WebP, GIF, BMP, TIFF, ICO, HEIC (die Fotos von iPhones), AVIF, JPEG XL, SVG, PSD und PSB (Photoshop), KRA (Krita), ORA (OpenRaster), XCF (GIMP), PDF, DjVu und die oben genannten RAW-Dateien. Außerdem TGA, QOI, PNM, DDS, OpenEXR und Radiance HDR. JPEG-Dateien erkennt es als `.jpg`, `.jpeg`, `.jpe` und `.jfif`, und auch Bilder ohne Dateiendung. Speichern kann es als JPEG, PNG, WebP, BMP, TIFF und ICO. Eine ICO-Datei enthält mehrere Größen, von 16 bis höchstens 256 Pixel. HEIC und AVIF werden nur geöffnet: Ein geändertes Bild speichern Sie in einem der anderen Formate, und die **Stapelverarbeitung (B)** macht aus einem ganzen Ordner mit iPhone-Fotos JPEG-Dateien (wählen Sie dort als Format JPEG).

**Dateien mit Ebenen** (Photoshop, Krita, OpenRaster, GIMP) sehen Sie als fertiges Bild; die Ebenen selbst lassen sich hier nicht bearbeiten. Eine Erweiterung, die zum Programm gehört, liest sie: **Photoshop, Krita, GIMP** unter **Einstellungen → Erweiterungen**. Photoshop und Krita speichern das fertige Bild neben den Ebenen; ist das ausgeschaltet („Kompatibilität maximieren“ in Photoshop), kann die Datei nicht gezeigt werden. GIMP speichert es nicht, deshalb setzt der Betrachter die Ebenen selbst zusammen: Deckkraft, Masken, Gruppen und Ebenenmodi. Zwei Dinge fehlen: die Filter, die GIMP 3 neben einer Ebene aufbewahrt, und der Modus „Farbe entfernen“.

### Stimmen die Farben?

Ein Bild kann ein **Farbprofil** enthalten: Es sagt, was seine Zahlen bedeuten. Kameras mit der Einstellung Adobe RGB und Telefone (Display P3) verwenden andere als das übliche sRGB, und ein Programm, das dies nicht beachtet, zeigt solche Bilder etwas blass. Der Betrachter liest das Profil des Bildes und auch das Zeichen, das viele Kameras statt eines Profils nur in die EXIF-Daten schreiben.

- **Auf dem Bildschirm** werden die Farben in die Ihres Monitors umgerechnet: unter Windows mit dem Profil, das in der Farbverwaltung von Windows gewählt ist, unter Linux mit X11 mit dem, das der Desktop gesetzt hat. Unter Wayland übernimmt der Desktop den Teil des Monitors selbst. Unter macOS wird das Profil des Monitors noch nicht verwendet.
- **Das Bild selbst ändert sich nicht.** Bearbeitet und als JPEG, PNG, WebP oder TIFF gespeichert, behält es sein Profil und alle seine Farben. BMP und ICO können kein Profil enthalten, dort werden die Farben zu sRGB; ebenso beim Drucken, in der Zwischenablage und beim Hintergrundbild.
- Die Seitenleiste zeigt den Namen des Profils unter **Farbprofil**, wenn es nicht sRGB ist.
- **Einstellungen → Ansicht → Exakte Farben** schaltet es aus, zum Vergleichen.

### Was sind Erweiterungen?

Zusätzliche Funktionen unter **Werkzeuge → Erweiterungen** oder weitere Dateiarten. Der Videoplayer, die KI-Bildwerkzeuge und die Erweiterung für PDF und DjVu gehören zum Programm und sind eingeschaltet. **Textdokumente** laden Sie auf der Seite „Verwalten“ mit einer Schaltfläche, und dort entfernen Sie sie auch wieder; die geladene Datei liegt im Ordner `plugins/text-documents/downloaded`. Andere Erweiterungen schreiben andere Leute: So eine ist ein Ordner, den Sie in den unter **Einstellungen → Erweiterungen** gezeigten Ordner legen; dort schalten Sie sie auch ein. Sie darf alles, was jedes andere Programm auch darf, schalten Sie also nur ein, wem Sie vertrauen. So schreibt man eine: [plugins.md](https://github.com/JoeSz/ExoImageViewer/blob/main/docs/plugins.de.md).

### Gibt es andere Farben und Symbole?

![Vier der siebzehn Skins](pictures/skins-de.webp)

Ja: **Einstellungen → Darstellung**. Siebzehn Skins sind beim Programm dabei. **Nachtblau** (dunkel), **Papier** (hell) und **Hoher Kontrast** ändern die Farben, **Linien-Symbole** die Symbole, die übrigen elf (Breeze, Fluent, Garuda, Solar, Suite, Pastel, FM Color, Plump, Flat Color, Poly, Ultimate) beides, mit Pastellfarben. **Salon** ist das Aussehen des Bildbrowsers (ExoImageBrowser). Ein Klick zeigt einen Skin sofort, er bleibt aber erst mit **OK**. Sie können auch eigene machen: Ein Skin ist ein Ordner oder eine Zip-Datei mit einer Textdatei für die Farben und auf Wunsch mit SVG-Symbolen, ein Programm ist nicht darin. Eine Zip-Datei muss nicht entpackt werden, sie kommt einfach in den Ordner, den **Ordner öffnen** zeigt. So entsteht einer: [skins.md](https://github.com/JoeSz/ExoImageViewer/blob/main/docs/skins.de.md). Unter Windows und auf dem Mac behalten die Eingabefelder die helle oder dunkle Farbe des Systems.

**Jede Farbe eines Skins können Sie selbst ändern**, jederzeit: **Einstellungen → Darstellung → Farben dieses Skins**. Klicken Sie auf eine Farbe und wählen Sie eine andere, oder geben Sie sie ein: `#c58be6`. Alle Fenster zeigen sie sofort, behalten wird sie mit **OK**. Jeder Skin merkt sich seine eigenen Änderungen, getrennt für die helle und die dunkle Darstellung; eine Schaltfläche daneben nimmt sie wieder weg. Die Dateien des Skins bleiben unberührt.

**Die Symbole** können auch von einem anderen Skin kommen: **Einstellungen → Darstellung → Symbole**. Die Farben bleiben die des gewählten Skins.

### Was steht wirklich in einer Datei?

![Die Bytes eines Fotos, seine Teile farbig](pictures/hex-de.webp)

**Werkzeuge → Bytes der Datei (HEX)…** (**Strg+Umschalt+H**) zeigt jedes Byte des geöffneten Bildes und folgt Ihnen beim Blättern zum nächsten. Die Teile sind farbig: EXIF, Titel und Stichwörter, Farbprofil, kleine Vorschau, Bilddaten und was hinter dem Ende des Bildes steht (zum Beispiel der Film eines bewegten Fotos). Ein Klick auf einen Teil in der Liste springt dorthin. Sie können nach Text oder nach Bytes (`FF D8`) suchen, zu einer Adresse gehen, mit der Maus auswählen und kopieren.

**Bytes ändern:** Ist das eingeschaltet, können Sie auch in die Datei schreiben, in die Spalte der Bytes oder in die des Textes (**Tab** wechselt). Beim **Überschreiben** bleibt die Datei gleich groß und **Entf** schreibt Nullen; beim **Einfügen** (Taste **Einfg**) kommen die Bytes dazwischen, und **Entf** nimmt das Markierte heraus. Geändertes ist rot unterstrichen. **Strg+Z** und **Strg+Y** machen rückgängig und wiederholen, **Strg+V** fügt ein. Ein Doppelklick auf einen Teil in der Liste markiert ihn ganz; so lässt sich zum Beispiel leicht herausnehmen, was hinter dem Ende des Bildes steht. Die Datei wird erst nach **Speichern…** angerührt, und das Programm fragt vorher, ob es sie überschreiben oder eine neue anlegen soll. Falsche Bytes können ein Bild zerstören, eine neue Datei ist deshalb der sichere Weg.

### Sendet es etwas ins Internet?

Von selbst nicht. Drei Dinge nutzen das Netz, und nur, wenn Sie ihre Schaltfläche drücken: die Karte zu einem Foto (OpenStreetMap), das Suchen und Laden einer neueren Version (GitHub) und das Laden der KI-Modelle (Hugging Face, Python Package Index). Ihre Bilder verlassen Ihren Computer nicht. Eine Ausnahme ist möglich, und nur, wenn Sie sie erlauben: „Wohin das Bild darf“ in den Einstellungen des KI-Assistenten ist anfangs auf diesen Computer beschränkt, Sie können aber Ihr eigenes Netz oder das Internet erlauben.

### Unter Linux startet es nicht

Eine heruntergeladene Datei muss zuerst ausführbar gemacht werden: `chmod +x DATEI` oder in ihren Eigenschaften im Dateimanager. Das normale Programm braucht Qt 6.8 oder neuer und fontconfig aus dem System. Fehlt etwas, nennt ein Fenster es und zeigt den Befehl zum Installieren. Im AppImage sind diese Bibliotheken enthalten.

### Normales Programm oder AppImage?

Das normale Programm besteht aus zwei Dateien in einem Ordner: `exoimageviewer`, die Sie starten, und `exoimageviewer.app` daneben. Es startet schneller, braucht weniger Speicher und nutzt das Qt 6 des Systems. Das AppImage ist eine einzige Datei. Das AppImage bringt Qt und das Breeze-Aussehen von KDE mit, für Systeme ohne Qt 6. Unter **Einstellungen → Aussehen von Schaltflächen und Listen** ändern Sie das Aussehen.

### Wie bekomme ich eine neuere Version?

**Hilfe → Über ExoImageViewer → Neuere Version suchen**, dann **Jetzt aktualisieren**. Die neue Datei wird von GitHub geladen, geprüft und einmal probeweise gestartet. Erst danach ersetzt sie die alte. Geht etwas schief, bleibt die alte Version. Auf dem Mac und bei schreibgeschütztem Ordner führt die Schaltfläche nur zur Download-Seite.

### Wo liegen die Einstellungen?

Üblicherweise neben dem Programm, in `exo-data/viewer/settings`. Kann dort nichts geschrieben werden, in Ihrem eigenen Ordner: unter Linux `~/.config/exo/viewer`, unter Windows `%APPDATA%\exo\viewer`. Die Datei heißt `settings-linux.toml` oder `settings-windows.toml`. Sie sehen und ändern den Ort unter **Einstellungen → Speicherorte**.

### Wie viel Speicher braucht es?

Ein offenes Bild liegt entpackt im Speicher und braucht deshalb viel mehr als seine Datei. Die zwei nächsten und die zwei vorigen Bilder werden vorab geladen. Ist der Speicher knapp, wird nichts vorab geladen. Die Grenze steht in den Einstellungen.
