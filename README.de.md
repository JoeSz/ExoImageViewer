# ExoImageViewer

[English](README.md) · [Magyar](README.hu.md) · Deutsch

![Das Hauptfenster, halb hell und halb dunkel](docs/pictures/main-de.webp)

Ein schneller Bildbetrachter für Linux, Windows und macOS. Foto öffnen, durch den Ordner blättern, zuschneiden, verbessern, darauf
zeichnen, umwandeln: alles in einem Programm, ohne etwas zu installieren.

### [📖 Benutzerhandbuch](docs/guide/de.md) · [🛠 Für Entwickler](docs/developer/de.md) · [⬇ Herunterladen](#herunterladen)

- **Schnell.** In Rust geschrieben, ohne Browser darin. Die nächsten Bilder werden im Voraus geladen, beim Blättern gibt es kein Warten. [Gemessen](#wie-schnell-ist-er)
- **Anpassbar.** Sie wählen die Schaltflächen der Werkzeugleiste und ihre Reihenfolge, hell oder dunkel, einen von siebzehn Skins, was das Mausrad tut und welche Leisten zu sehen sind. Oder Sie blenden alles außer dem Bild aus.
- **Vielseitig.** JPEG, PNG, WebP, GIF, APNG, TIFF, HEIC vom iPhone, AVIF, JPEG XL, SVG, Photoshop (PSD), Krita, GIMP, PDF, DjVu, RAW-Fotos und mehr; Word, Excel, E-Books und Texte mit einer Erweiterung, die auf Wunsch geladen wird; Videos mit dem mpv Ihres Systems.
- **Ihre Bilder bleiben bei Ihnen.** Die KI-Funktionen laufen auf Ihrem eigenen Computer. Nichts geht ins Internet, solange Sie nicht eine Schaltfläche dafür drücken.
- **Frei und quelloffen.** GPL-3.0, keine Werbung, kein Konto, keine Datensammlung. Deutsch, Englisch und Ungarisch.

## So sieht er aus

| Alles zur Hand: Ordner, kleine Bilder, alles über das Foto | Licht, Kontrast, Farben, Gradationskurve |
|---|---|
| ![Ordnerbaum, Bilderleiste und Seitenleiste](docs/guide/pictures/window-de.webp) | ![Ein Bild verbessern](docs/pictures/adjust-de.webp) |
| **Pfeile, Sprechblasen, Nummern, deckende Balken** | **Viele Bilder auf einmal** |
| ![Auf ein Bild zeichnen](docs/pictures/draw-de.webp) | ![Stapelverarbeitung](docs/pictures/batch-de.webp) |
| **Worin sich zwei Bilder unterscheiden** | **Animationen aus Ihren Bildern** |
| ![Zwei Bilder, die Unterschiede sind rot](docs/guide/pictures/compare-de.webp) | ![Eine Animation erstellen](docs/guide/pictures/animation-de.webp) |
| **Etwas anderes in einen übermalten Teil zeichnen, auf Ihrem eigenen Computer** | **Siebzehn Skins** |
| ![Vorher und nachher](docs/pictures/change-de.webp) | ![Vier der Skins](docs/pictures/skins-de.webp) |

## Was er kann

Die Überschriften führen zur ausführlichen Beschreibung im [Benutzerhandbuch](docs/guide/de.md).

| | |
|---|---|
| **[Ansehen](docs/guide/de.md#tasten-und-maus)** | Blättern mit Tasten, Mausrad oder Bilderleiste, Ordnerbaum, Zoom von eingepasst bis 900 %, Lupe, Vollbild, nur das Bild ohne Leisten; Histogramm, Kamera, Belichtung und der Ort auf einer Karte |
| **[Vergleichen](docs/guide/de.md#zwei-bilder-vergleichen)** | Zwei Bilder nebeneinander oder abwechselnd, die Unterschiede rot markiert |
| **[Bearbeiten](docs/guide/de.md#bearbeiten)** | Zuschneiden, Größe ändern, drehen, gerade richten (JPEG verlustfrei), Licht, Farben, Gradationskurve, Verbessern mit einem Klick, Filter, selektiver Fokus, rote Augen, Wasserzeichen, RAW-Fotos |
| **[Zeichnen](docs/guide/de.md#bearbeiten)** | Pfeile, Rahmen, Text, Sprechblasen, Nummern, andere Bilder und ein deckender Balken, der etwas endgültig verbirgt |
| **[Dokumente](docs/guide/de.md#animationen-dokumente-und-raw)** | PDF und DjVu Seite für Seite mit ihrem Text; Word, Excel, PowerPoint, E-Books; eine fotografierte Seite gerade, glatt und weiß |
| **[Animationen](docs/guide/de.md#eine-animation-erstellen) und [Videos](docs/guide/de.md#videos)** | GIF, APNG und WebP Bild für Bild, aus Bildern erstellt oder geändert; Videos mit Tonspuren und Untertiteln, jedes Einzelbild als Foto |
| **[KI auf Ihrem Computer](docs/guide/de.md#bilder-verbessern-mit-ki)** | Vergrößern, Hintergrund, Gegenstände oder Rauschen entfernen, das Motiv auswählen, Text lesen; Titel, Beschreibung und Schlagwörter, Antworten zu Bildern und Dokumenten; etwas anderes in einen übermalten Teil zeichnen |
| **[Beschreibung und Daten](docs/guide/de.md#bearbeiten)** | Titel, Schlagwörter, Bewertung und Kameradaten, in der Datei selbst geändert oder daraus entfernt |
| **[Viele Bilder auf einmal](docs/guide/de.md#stapelverarbeitung)** | Fünfzehn Schritte in beliebiger Reihenfolge, neue Namen, Rezepte; auch in der [Befehlszeile](docs/guide/de.md#befehlszeile) |
| **[Bildschirmfotos](docs/guide/de.md#bildschirmfotos)** | Alle Monitore in ihren echten Pixeln, ein Fenster, ein Bereich, eine Serie; bereit neben der Uhr |
| **[Verschlüsseln und verstecken](docs/guide/de.md#verschlüsseln-und-verstecken)** | Dateien und Ordner mit Passwort (Format age), Dateien in Bildern versteckt; verschlüsselte Bilder lassen sich ansehen und bearbeiten, entschlüsselt nur im Arbeitsspeicher |
| **[Dateien](docs/guide/de.md#dateien-andere-programme-kleine-helfer)** | Zehn Lieblingsordner mit einer Taste, umbenennen, Papierkorb, „Öffnen mit“, [Drucken](docs/guide/de.md#drucken) mit Vorschau, Hintergrundbild, die Bytes einer Datei |
| **[Einstellungen](docs/guide/de.md#die-einstellungen-seite-für-seite)** | Werkzeugleiste, eigene Schaltflächen, Skins, Schriftgröße, Symbol neben der Uhr, Dateitypen, Erweiterungen |

## Wie schnell ist er?

![Die gemessenen Zeiten](docs/pictures/speed-de.svg)

| Fotos mit 24 Megapixeln | Zeit |
|---|---|
| vom Programmstart, bis das Foto da ist | 195 ms (183 bis 207, fünf Starts) |
| nächstes Foto, schon geladen | 8 ms (6 bis 17, elf Fotos) |

Gemessen mit Version 0.13 auf einem Laptop (Core 7 240H) in einem virtuellen Linux; das Auffrischen des Bildschirms kommt hinzu.
`EXOIMAGEVIEWER_TIMING=1 exoimageviewer foto.jpg` zeigt die Zeiten auf Ihrem eigenen Computer.

## Herunterladen

Auf der [Seite der Veröffentlichungen](https://github.com/JoeSz/ExoImageViewer/releases/latest):

| System | Datei |
|---|---|
| Windows 10 / 11 | `exoimageviewer-VERSION-windows-x86_64.zip` |
| Linux, mit dem Qt 6 des Systems | `exoimageviewer-VERSION-linux-x86_64.tar.gz` |
| Linux, Reserve: alles in einer Datei | `exoimageviewer-VERSION-linux-x86_64.AppImage` |
| macOS (Apple / Intel) | `exoimageviewer-VERSION-macos-arm64.zip` / `…-x86_64.zip` |

- **Windows:** `.zip` entpacken und `exoimageviewer.exe` starten. Die einzelne `.exe` ist dasselbe Programm ohne die Erweiterungen (Videos, KI).
- **Linux:** `.tar.gz` entpacken und `exoimageviewer` starten; `exoimageviewer.app` und `plugins` müssen daneben bleiben. Es braucht Qt 6.8
  oder neuer aus dem System: ausprobiert unter Ubuntu 26.04, Fedora 44 und Arch. Fehlt etwas, sagt ein
  Fenster, was zu installieren ist.
- **AppImage:** nur für den Fall, dass das normale Programm nicht startet; es bringt sein eigenes Qt mit. Zuerst ausführbar machen (`chmod +x DATEI`).
- **Windows, macOS:** Die Dateien sind nicht signiert. Das System kann beim ersten Start nachfragen; Windows mit Smart App Control
  kann den Start verweigern. Die macOS-Version entsteht automatisch, und noch niemand hat sie ausprobiert.

Das Programm läuft aus jedem Ordner. Auf Wunsch trägt es sich in das Startmenü und unter „Öffnen mit“ ein, und auf Wunsch aktualisiert es sich selbst.

### Erweiterungen

In jedem Download stecken die Erweiterungen für sein System; nur die einzelne `.exe` hat keine. Sie lassen sich einzeln ausschalten.

| Erweiterung | Woher sie kommt |
|---|---|
| Videoplayer, KI-Bildwerkzeuge, KI-Assistent, KI-Bildbearbeitung, Cloud-Dienste (OpenAI mit Schlüssel, Ihr ChatGPT-Abo), Verschlüsseln und Verstecken, PDF und DjVu | in jedem Download |
| Textdokumente (Word, Excel, PowerPoint, E-Books …) | **Einstellungen → Erweiterungen → Laden** |
| Beispiel-Erweiterung für alle, die selbst eine schreiben möchten | in jedem Download, **ausgeschaltet**, bis Sie sie einschalten |
| Die von anderen oder Ihre eigene | in den Ordner, den **Einstellungen → Erweiterungen → Ordner öffnen** zeigt; wie man eine schreibt: [für Entwickler](docs/developer/de.md#eine-erste-erweiterung) |

## Für Entwickler

**[Bauen](docs/developer/building.de.md)** unter Ubuntu, Fedora und Arch, Schritt für Schritt · **[der Quellcode](docs/developer/code.de.md)**: was wo steht · **[für Entwickler](docs/developer/de.md)**: Überblick, Testen, eine erste Erweiterung. Was sich hinzufügen lässt: [Erweiterungen](docs/plugins.de.md) in jeder Programmiersprache, [Skins](docs/skins.de.md) ohne Programmieren, [Übersetzungen](docs/developer/de.md#texte-und-sprachen); was sich geändert hat: [CHANGELOG.md](CHANGELOG.md) (auf Englisch).

Er gehört zusammen mit dem [ExoImageBrowser](https://github.com/JoeSz/ExoImageBrowser) (Fotos ordnen und suchen) und [ExoMotion](https://github.com/JoeSz/ExoMotion) (Videos und Bildschirmaufnahme). Jedes der Programme läuft auch allein.

## Lizenz

GPL-3.0-or-later ([LICENSE](LICENSE)). Die Papirus-Symbole stehen unter GPL-3.0 ([ui/icons/papirus](ui/icons/papirus)). Die ungarischen Wortstämme des Textlesers (`plugins/image-ai/hungarian.words`) stammen aus Magyar Ispell von László Németh und Ferenc Godó, unter MPL 2.0 oder LGPL 3 oder neuer.
