# ExoImageViewer: für Entwickler

Sprachen: [English](en.md) · [Magyar](hu.md) · Deutsch

Wie das Programm aufgebaut ist, wie man es baut, startet und testet, und wie man etwas hinzufügt: eine Erweiterung, einen Skin, eine Sprache oder eine Änderung am Programm selbst.
Was es für seine Benutzer tut, steht im [Benutzerhandbuch](../guide/de.md).

| Ich möchte … | Hier steht es |
|---|---|
| … eine Funktion hinzufügen, ohne das Programm zu ändern | [Eine erste Erweiterung](#eine-erste-erweiterung), dann [Eine Erweiterung schreiben](../plugins.de.md) |
| … Farben und Symbole ändern | [Einen Skin erstellen](../skins.de.md) (ohne Programmieren) |
| … es in meine Sprache übersetzen | [Texte und Sprachen](#texte-und-sprachen) |
| … es bauen oder das Programm selbst ändern | [Bauen](#bauen) und alles danach |
| … einen Fehler melden | [Fehler und Vorschläge](#fehler-und-vorschläge) |

## Die Teile

Das Programm ist in Rust geschrieben, seine Fenster in [Slint](https://slint.dev). Es steckt kein Browser darin und keine Speicherbereinigung; Schaltflächen und Listen zeichnet unter Linux Qt, unter Windows und macOS Slint selbst.

```mermaid
flowchart LR
    ui["ui/*.slint<br>die Fenster"] <--> app["src/app.rs, src/app/<br>verbindet Fenster und Arbeit"]
    app --> work["src/<br>die Arbeit, ohne Fenster"]
    work --> core["crates/exoimage-core<br>Bilddateien, Daten, Erweiterungen"]
    work <-->|JSON-Zeilen und<br>gemeinsamer Speicher| plugins["plugins/<br>eigene Programme"]
    browser["ExoImageBrowser"] --> core
```

| Ordner | Was darin ist |
|---|---|
| `ui/` | die Fenster; `main.slint` ist das Hauptfenster, in `tr.slint` stehen die Texte, die Rust verwendet |
| `src/app.rs`, `src/app/` | was geschieht, wenn man etwas anklickt: eine Datei für jedes Fenster oder jede Leiste |
| `src/` | die Arbeit selbst, eine Datei je Thema: `prefetch.rs` Vorladen, `edit/` ein Bild ändern, `batch/` viele Bilder, `screenshot/`, `print.rs`, `settings.rs` … Die ersten Zeilen jeder Datei sagen, wofür sie da ist. |
| `crates/exoimage-core/` | gemeinsam mit dem [ExoImageBrowser](https://github.com/JoeSz/ExoImageBrowser): Bilddateien lesen und schreiben (`image_io/`), Dateitypen, kleine Bilder, Erweiterungen finden und ausführen (`plugins/`), Ollama einrichten (`setup/`) |
| `crates/layered/` | liest die Dateien von Photoshop, Krita, OpenRaster und GIMP; bei GIMP legt es die Ebenen selbst übereinander (`blend.rs`) |
| `plugins/` | die mitgelieferten Erweiterungen und zwei Beispiele |
| `../exocommon/` | neben dem Projekt: das Einstellungsfenster und die Skins aller Exo-Programme ([exocommon](https://github.com/JoeSz/exocommon)) |
| `lang/` | die Übersetzungen |
| `docs/` | das Benutzerhandbuch (es steckt auch im Programm), diese Seiten, die Anleitungen für Erweiterungen und Skins |
| `tools/` | die Skripte, die die Pakete erstellen |

`src/main.rs` und `src/starter.rs` sind nur die kleine Datei, die angeklickt wird. Unter Linux lädt sie das eigentliche Programm (`exoimageviewer.app`, eine Bibliothek) erst beim Start, damit sie noch etwas sagen kann, wenn Qt fehlt.

### Wie ein Bild auf den Bildschirm kommt

1. `src/folder.rs` kennt die Bilder des Ordners und ihre Reihenfolge.
2. `src/prefetch.rs` hat einige Threads, die das Bild und seine Nachbarn lesen. Sie bleiben bis zur Grenze aus den Einstellungen im Speicher, darum ist das nächste Bild sofort da.
3. `crates/exoimage-core/src/image_io/load.rs` erkennt die Datei an ihren ersten Bytes, nicht am Namen, und entpackt sie. Besondere Formate haben daneben eigene Dateien (`heic.rs`, `jxl.rs`, `layers.rs`, `svg.rs`). Farbprofile verändern die Pixel nicht, sie bleiben daneben (`LoadedImage::colours`) und zählen erst beim Zeichnen (`colour.rs`, `src/app/colours.rs`).
4. `src/view/` zeichnet den sichtbaren Teil in der nötigen Größe. Kleinere Kopien entstehen vorher, darum bleibt das Zoomen schnell.

**Im Thread des Fensters läuft nichts Langsames.** Die Arbeit geht in einen eigenen Thread, und ihr Ergebnis kommt mit `slint::invoke_from_event_loop` zurück; `in_thread` in `src/app.rs` erledigt beides.

### Wie ein Bild gespeichert wird

Eine neue Datei wird zuerst neben die alte geschrieben und tritt erst dann in einem Schritt an ihre Stelle (`write_atomic` in `image_io/save.rs`). Geht etwas schief, ist die alte noch da. Änderungen werden als Liste von Schritten gehalten (`src/edit/`), darum lässt sich jede rückgängig machen, und nur gedrehte oder zugeschnittene JPEG-Dateien werden geändert, ohne sie zu entpacken.

## Bauen

Nötig ist ein aktuelles stabiles Rust ([rustup](https://rustup.rs)). Unter Linux außerdem Qt 6 mit seinen Header-Dateien, ein C++-Compiler, clang, cmake und libjpeg-turbo.

Arch Linux:

```bash
sudo pacman -S --needed rustup base-devel clang cmake pkgconf qt6-base qt6-svg qt6-wayland libjpeg-turbo
rustup default stable
git clone https://github.com/JoeSz/exocommon.git
git clone https://github.com/JoeSz/ExoImageViewer.git
cd ExoImageViewer
QMAKE=/usr/bin/qmake6 cargo build
target/debug/exoimageviewer bild.jpg
```

`exocommon` ist das gemeinsame Einstellungsfenster aller Exo-Programme; es muss neben dem Ordner des Projekts liegen.

(Unter Linux legt `cargo run` allein die Bibliothek des Programms nicht neben den Starter.)

Debian 13, Windows und macOS: Jeder Schritt steht in [.github/workflows/build.yml](../../.github/workflows/build.yml), mit den Namen aller Pakete. Hat das System kein libjpeg-turbo 3, bauen Sie mit `TURBOJPEG_SOURCE=vendor` und `--features bundled-jpeg`. Auch das Programm für Windows lässt sich unter Linux bauen, mit `--target x86_64-pc-windows-gnu`.

Die Erweiterungen werden zusammen mit dem Programm gebaut. Während der Arbeit liegen sie als einzelne Programme in `target/debug`; das Programm sucht jede neben sich in `plugins/NAME`, zusammen mit ihrer `plugin.toml`. So kommt am einfachsten alles an seinen Platz:

```bash
QMAKE=/usr/bin/qmake6 cargo build --release
tools/pack-linux.sh          # dist/linux/exoimageviewer/ : das Programm mit Erweiterungen und Skins, startbereit, und das .tar.gz
```

## Testen

```bash
cargo build --workspace --bins                              # die Tests starten die Erweiterungen
cargo test --workspace                                      # alle Tests
cargo test --lib sealed                                     # nur die mit diesem Wort im Namen
cargo clippy --workspace --all-targets -- -D warnings       # darf nichts melden
cargo fmt
```

- Die Tests stehen am Ende der Datei, zu der sie gehören. Ihre Bilder zeichnen sie beim Laufen (`crates/exoimage-core/src/test_fixtures.rs`), darum gibt es im Projekt keine Bilddateien dafür, und es bleibt nichts zurück.
- Kein Test braucht das Internet oder ein echtes Modell. Server werden nachgeahmt.
- Tests mit der Marke `ignored` brauchen etwas, das nicht überall vorhanden ist, zum Beispiel einen Desktop; der Grund steht daneben.

Nützlich beim Ausprobieren:

| Variable | Wirkung |
|---|---|
| `EXOIMAGEVIEWER_TIMING=1` | schreibt ins Terminal, was wie lange dauert |
| `EXOIMAGEVIEWER_SETTINGS=DATEI` | andere Einstellungen als Ihre eigenen; auch Erweiterungen und Skins werden dann neben dieser Datei gesucht |
| `EXOIMAGEVIEWER_MPV=DATEI` | dieses libmpv für die Tests des Videoplayers |
| `EXOIMAGEVIEWER_MODELS=ORDNER` | damit führen die Tests auch die echten KI-Modelle von `image-ai` aus, wenn sie da sind |

## Eine erste Erweiterung

Eine Erweiterung lässt sich in jeder Sprache schreiben. Diese ist in Python, für Linux und macOS, und zeigt die Größe des Bildes als Text.

1. **Einstellungen → Erweiterungen → Ordner öffnen.** Legen Sie dort einen Ordner `picture-size` an.
2. Legen Sie eine Datei `plugin.toml` hinein:

   ```toml
   api = 2
   type = "program"
   name = "Picture size"
   names = { de = "Bildgröße" }
   version = "1.0.0"
   file = "picture-size"

   [[action]]
   id = "size"
   label = "Size of the picture"
   labels = { de = "Größe des Bildes" }
   output = "text"
   ```

3. Und daneben das Programm `picture-size`:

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

4. **Erneut prüfen**, einschalten, dann **Werkzeuge → Erweiterungen → Größe des Bildes**.

![Die neue Erweiterung hat geantwortet](pictures/plugin-de.webp)

Eine Erweiterung kann auch das Bild ändern, nur den ausgewählten Teil bekommen oder das, was der Benutzer übermalt hat, Modelle laden oder ganz neue Arten von Dateien öffnen. All das steht mit jeder Nachricht und einem Beispiel für jede Art in **[Eine Erweiterung schreiben](../plugins.de.md)**. Als Anfang eignen sich die Ordner [plugins/example-program](../../plugins/example-program) und [plugins/example-library](../../plugins/example-library).

![Die Seite der Erweiterungen](../guide/pictures/plugins-de.webp)

Die eigenen Erweiterungen des Programms arbeiten genauso:

| Erweiterung | Was sie tut | Was man von ihr lernen kann |
|---|---|---|
| `image-ai` | vergrößern, entfernen, Text lesen | Modelle, Fortschritt, Grafikkarte oder Prozessor |
| `ai-assistant` | Beschreibungen mit einem Sprachmodell | Stücke eines Textes, während er entsteht |
| `ai-image-edit` | zeichnet in einen übermalten Teil | mit einem Server sprechen |
| `cloud-services` | Modelle im Internet | der einzige Teil, der dorthin darf |
| `secret-files` | verschlüsseln und verstecken | Ergebnisse nur für das Programm (`data`) |
| `video-player` | Videos | ein Programm, das weiterläuft und zeichnet |
| `pdf-djvu`, `text-documents` | Dokumente | Dateien Seite für Seite, mit `document-host` |
| `layered-pictures` | Bilder | Dateien von Photoshop, Krita, OpenRaster und GIMP, mit `crates/layered` |

## Skins

Ein Skin ist ein Ordner oder eine ZIP-Datei mit Farben und, wenn Sie möchten, Symbolen. Es steckt kein Programm darin, man muss also nicht programmieren können. **[Einen Skin erstellen](../skins.de.md)** nennt jede Farbe und den Namen jedes Symbols. Derselbe Skin funktioniert auch im ExoImageBrowser und in ExoMotion.

![Die Seite der Skins](pictures/appearance-de.webp)

## Texte und Sprachen

Der Text im Programm ist englisch: `@tr("Rotate left")` in den `.slint`-Dateien und die Funktionen in `ui/tr.slint` für Texte, die aus Rust kommen. Die Übersetzungen stehen in `lang/SPRACHE/LC_MESSAGES/exoimageviewer.po` und werden in das Programm eingebaut. [Poedit](https://poedit.net) oder jeder Texteditor öffnet sie.

**Einen Text verbessern:** Ändern Sie die Zeile `msgstr` unter dem englischen Text.

**Eine neue Sprache**, zum Beispiel Französisch:

1. Kopieren Sie `lang/de` nach `lang/fr` und übersetzen Sie die Zeilen `msgstr`. Was fehlt, bleibt englisch.
2. Nehmen Sie die Sprache in die Liste in `ui/settings_window.slint` auf und ihr Kürzel in `src/app.rs` dort, wo `"hu"` und `"de"` stehen (an drei Stellen).
3. Das Benutzerhandbuch: Kopieren Sie `docs/guide/en.md` nach `fr.md`, übersetzen Sie es und nehmen Sie es in `LANGUAGES` in `src/guide.rs` auf. Das kann auch später kommen.
4. Die Erweiterungen nennen ihre Namen selbst: `names` und `labels` in jeder `plugin.toml`.

Kurze Wörter sind am besten: Eine Schaltfläche ist auf Deutsch oder Ungarisch leicht doppelt so lang wie auf Englisch. Sehen Sie sich die Fenster also einmal in Ihrer Sprache an.

## Das Programm ändern

- **Ein Thema, eine Datei.** Die Arbeit kennt die Fenster nicht (`src/`), die Fenster arbeiten nicht (`src/app/`, `ui/`). So lässt sich das meiste ohne Fenster testen.
- **Eine neue Funktion des Hauptfensters** hat meist vier Teile: den Eintrag in `ui/main.slint`, einen Callback, die Funktion in `src/app/` und die Übersetzungen.
- **Kommentare sagen, warum**, auf Englisch und in einfachen Worten. Was geschieht, sagt der Code.
- **Keine neue Abhängigkeit ohne Not.** Bei jeder Zeile in `Cargo.toml` steht, wofür sie da ist.
- **Die Bilder der Menschen bleiben bei ihnen.** Nichts geht ins Internet, solange der Benutzer nicht eine Schaltfläche dafür gedrückt hat, und Verschlüsseltes kommt nie unverschlüsselt auf die Festplatte. Änderungen, die daran rühren, werden nicht übernommen.
- Nach einer Änderung am Benutzerhandbuch erstellt `target/debug/exoimageviewer --write-guide docs/guide` seine Webseiten neu.

## Veröffentlichungen

Die Version steht in `Cargo.toml`. Ein Tag mit derselben Nummer (`v0.46.0`) startet den Bau auf GitHub: Tests, dann die Pakete für Linux, Windows und macOS, am Ende die Veröffentlichung mit den Prüfsummen. Die Namen der Dateien müssen so bleiben, denn **Neuere Version suchen** im Programm sucht nach ihnen.

## Fehler und Vorschläge

Schreiben Sie bitte in die [Issues](https://github.com/JoeSz/ExoImageViewer/issues): was Sie getan haben, was Sie erwartet haben und was stattdessen geschah. **Hilfe → Über ExoImageViewer** nennt die Version, und unter **Einstellungen → Status** kopiert eine Schaltfläche, was das Programm auf Ihrem System gefunden hat. Macht eine bestimmte Datei Ärger, hilft es am meisten, sie zu haben; sehen Sie vorher nach, ob etwas Privates darin steckt (**Werkzeuge → Bytes der Datei** zeigt, was sie enthält).

Bei einer größeren Änderung fragen Sie bitte zuerst dort, bevor Sie Arbeit hineinstecken. Die Lizenz ist GPL-3.0-or-later; was Sie beitragen, steht unter derselben.
