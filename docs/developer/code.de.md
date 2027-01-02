# Der Quellcode von ExoImageViewer

Sprachen: [English](code.en.md) · [Magyar](code.hu.md) · Deutsch

Für alle, die diesen Code zum ersten Mal sehen: was wo steht, was vom Start des Programms bis zum Bild auf dem Bildschirm geschieht, was wem gehört und wo Sie mit einer Änderung anfangen. Wie man das Programm baut: [Bauen](building.de.md). Der kurze Überblick und alles über Erweiterungen, Skins und Übersetzungen: [Für Entwickler](de.md).

- [Die Karte](#die-karte)
- [Vom Start bis zum Bild](#vom-start-bis-zum-bild)
- [Was wem gehört](#was-wem-gehört)
- [Die Threads](#die-threads)
- [Wie eine Änderung am Bild funktioniert](#wie-eine-änderung-am-bild-funktioniert)
- [Wie eine Erweiterung ausgeführt wird](#wie-eine-erweiterung-ausgeführt-wird)
- [Wo Sie anfangen](#wo-sie-anfangen)
- [Alle Dateien](#alle-dateien)

Jede Quelldatei beginnt mit einigen Zeilen, die sagen, wofür sie da ist. Wenn diese Seite und eine Datei sich widersprechen, hat die Datei recht. (Angaben wie "round 3, task 30" in diesen Zeilen sind Nummern einer alten Arbeitsliste, mehr bedeuten sie nicht.)

## Die Karte

Es gibt vier Schichten. Jede kennt nur die unter ihr.

| Schicht | Wo | Was sie tut |
|---|---|---|
| Fenster | `ui/*.slint` | was man sieht: Menüs, Schaltflächen, Felder. Hier wird nichts entschieden. |
| Verbindung | `src/app.rs`, `src/app/` | was bei einem Klick oder einer Taste geschieht; füllt die Fenster |
| Arbeit | `src/` | alles, was ohne Fenster geht und deshalb auch ohne Fenster getestet wird |
| Dateien | `crates/exoimage-core/` | Bilddateien lesen und schreiben, Erweiterungen ausführen; gemeinsam mit dem ExoImageBrowser |

Daneben stehen die Erweiterungen (`plugins/`), die eigene Programme sind, und der Ordner `../exocommon`: Er enthält das Einstellungsfenster, die Menüs, die Skins und die Orte für Einstellungen und Daten aller Exo-Programme.

Vier Dateien sollten Sie zuerst lesen, in dieser Reihenfolge:

1. `src/lib.rs`: die Befehlszeile und was das Programm mit ihr macht
2. den Anfang von `src/app.rs` bis `run`: der Zustand des Programms und der Start des Fensters
3. `src/prefetch.rs`: Bilder im Voraus laden
4. `src/view/render.rs`: Bilder zeichnen

## Vom Start bis zum Bild

**1. Die Datei, die man anklickt.** `src/main.rs` ist winzig. Unter Windows und macOS ruft sie sofort `exoimageviewer_app::main()` auf. Unter Linux ist sie der *Starter* (`src/starter.rs`): Er lädt das eigentliche Programm, eine Bibliothek daneben, erst zur Laufzeit und ruft deren Funktion `exoimageviewer_main` auf. Wenn Qt fehlt, schlägt das fehl, und der Starter kann trotzdem noch ein kleines Fenster öffnen, das die nötigen Pakete nennt.

**2. Die Befehlszeile.** `main()` in `src/lib.rs` liest sie. Arbeit ohne Fenster (`--batch`, `--no-gui`, `--series` ...) wird gleich dort erledigt, und das Programm endet. Sonst:

- `Settings::load()` liest die Einstellungen.
- `single_instance::claim` prüft, ob das Programm schon läuft, falls es nur einmal laufen soll. Dann bekommt jenes den Dateinamen, und dieses endet.
- `storage::begin()` findet die Ordner für Einstellungen und Daten und zieht ältere dorthin um.
- `app::run(...)` öffnet das Fenster und kehrt zurück, wenn es geschlossen wurde.

**3. Das Fenster.** `run` in `src/app.rs` erzeugt das `MainWindow`, legt den `AppState` an seinen Platz, startet die Threads zum Laden, verbindet jede Schaltfläche mit ihrer Funktion (`connect_callbacks`) und öffnet die Datei mit `open_path`. Dann läuft die Ereignisschleife, bis das Programm endet; zum Schluss werden die Einstellungen gespeichert.

**4. Der Ordner.** `open_path` erzeugt eine `FolderList` (`src/folder.rs`): alle Bilder des Ordners in ihrer Reihenfolge und die Stelle des aktuellen.

**5. Das Bild anfordern.** `show_path` ist der Kern, und jeder Weg zu einem anderen Bild endet dort. Dokumente gehen weiter an `src/app/pdf.rs`, Videos an `src/app/video.rs`. Bei einem Bild sagt die Funktion dem `Prefetcher`, was jetzt gebraucht wird: zuerst dieses Bild, dann zwei auf jeder Seite. Ist das Bild schon im Speicher, erscheint es sofort. Sonst bleibt das alte auf dem Bildschirm, bis das neue fertig ist.

**6. Laden.** Ein Thread des `Prefetcher` ruft `load_image` auf (`crates/exoimage-core/src/image_io/load.rs`). Die Funktion erkennt die Datei an den ersten Bytes, entpackt sie und dreht das Bild so, wie die Kamera es vermerkt hat. Aus dem Ergebnis macht `MipChain::build` kleinere Kopien, jede halb so groß wie die vorige. Beides zusammen ist ein `Prepared`.

**7. Zurück im Fenster.** Der Thread ruft über die Ereignisschleife `handle_prefetch_events` auf. Wartet der Benutzer noch auf dieses Bild, übernimmt `display` es: neuer `ViewState`, keine Änderungen, keine Auswahl, das Fenster nimmt die passende Größe an, `redraw`.

**8. Zeichnen.** `redraw` erzeugt einen Puffer mit genau so vielen Pixeln, wie die Zeichenfläche hat. `render_view` (`src/view/render.rs`) nimmt den sichtbaren Teil aus der am besten passenden Kopie und bringt ihn auf die richtige Größe. Dabei gehen die Farben vom Profil des Bildes in das des Monitors über (`src/app/colours.rs`). Was gerade offen ist, legt sich darüber: Effekte, die Zeichnung, die Ecken einer Seite. Den fertigen Puffer bekommt Slint als Bild (`set_canvas_image`) und zeigt ihn nur noch an.

`EXOIMAGEVIEWER_TIMING=1` schreibt die Zeiten der meisten dieser Schritte ins Terminal.

## Was wem gehört

| Typ | Datei | Was es ist |
|---|---|---|
| `AppState` | `src/app.rs` | alles, was das Hauptfenster weiß. Es gibt ihn genau einmal, auf dem Thread des Fensters; `with_state(\|st\| ...)` leiht ihn aus. |
| `Settings` | `src/settings.rs` | was in der Einstellungsdatei steht. Gehört dem `AppState`. Wird am Ende des Programms geschrieben; einige Fenster schreiben sie sofort. |
| `FolderList` | `src/folder.rs` | die Dateien des Ordners, ihre Reihenfolge und die aktuelle |
| `Prefetcher` | `src/prefetch.rs` | die Threads zum Laden und die Bilder im Speicher. Entscheidet, was weichen muss, wenn der Speicher dafür voll ist. |
| `LoadedImage` | `image_io/load.rs` | ein Bild, wie es aus seiner Datei kam: Pixel, Format, Ausrichtung, Farbprofil |
| `MipChain` | `src/view/render.rs` | seine kleineren Kopien zum Zeichnen |
| `Prepared` | `src/prefetch.rs` | beides zusammen. In einem `Arc`, damit Zwischenspeicher und Bildschirm dasselbe verwenden. |
| `ViewState` | `src/view/state.rs` | Zoom und Stelle: rechnet Punkte des Bildschirms in Punkte des Bildes um und zurück |
| `Selection`, `Shape` | `src/view/` | der ausgewählte Teil, in Pixeln des Bildes |
| `EditState` | `src/app.rs` | nur vorhanden, wenn das Bild geändert wurde: eine `History` und die `MipChain` des geänderten Bildes |
| `History`, `EditOp` | `src/edit/` | die Liste der Änderungen. Das Original bleibt immer erhalten. |
| `UnsavedGuard` | `src/edit/mod.rs` | merkt sich, was der Benutzer wollte, solange die Frage nach ungespeicherten Änderungen offen ist |
| `Plugin`, `Job`, `Answer` | `exoimage-core/src/plugins/` | eine gefundene Erweiterung, ein Auftrag an sie und was zurückkam |
| `Platform` | `src/platform.rs` | was sich zwischen den Systemen unterscheidet: Papierkorb, Bildschirmfotos, andere Programme starten |

Dazu gehören drei Regeln:

- **Rufen Sie `with_state` nie innerhalb von `with_state` auf.** Der Zustand liegt in einer `RefCell`, und das Programm würde mit einem Fehler enden. Funktionen, die den Zustand brauchen, während ihn schon jemand hat, bekommen ihn als `st: &mut AppState`.
- **Nur der Thread des Fensters fasst das Fenster und den Zustand an.** Andere Threads schicken ihr Ergebnis dorthin.
- **Stellen werden in Pixeln des Bildes angegeben**, nicht des Bildschirms, wo immer etwas Bestand haben muss (Auswahl, Zeichnung, Änderungen). Erst zum Zeichnen werden daraus Stellen auf dem Bildschirm.

Die meisten Leisten haben ihren Teil in einem Feld von `AppState`, das wie ihre Datei heißt: `draw`, `straighten`, `clear`, `tone`, `compare`, `pdf`, `video`. `None` heißt, dass die Leiste geschlossen ist. Andere Fenster (viele Bilder, Animation, Bytes, Verschlüsseln) behalten ihren Zustand in der eigenen Datei.

## Die Threads

Der Thread des Fensters darf nie warten. Alles, was länger als einen Augenblick dauern kann, läuft daneben.

| Wer | Datei | Wofür |
|---|---|---|
| Laden, 2 Threads | `src/prefetch.rs` | einer für das Bild, auf das der Benutzer wartet, der andere für die Nachbarn |
| `work` | `in_thread` in `src/app.rs` | eine einzelne Sache, nach der sich im Fenster etwas ändert. Das ist der übliche Weg. |
| `save` | `src/app.rs` | Speichern; das Programm wartet darauf, bevor es endet |
| kleine Bilder | `src/thumbs.rs` | nur die, die der Streifen zeigt, und einige daneben |
| `batch-1`, `-2` ... | `src/batch/run.rs` | viele Bilder |
| `pdf` | `src/pdf/worker.rs` | Seiten von Dokumenten; was zuletzt verlangt wurde, kommt zuerst |
| die Bilder einer Animation | `src/app/player.rs` | einige Bilder im Voraus |
| Zeichnungen | `src/app/vector.rs` | SVG scharf im aktuellen Zoom |
| `file-watch` | `src/app/editors.rs` | bemerkt, wenn ein anderes Programm die Datei ändert |
| `single-instance` | `src/single_instance.rs` | wartet auf Dateinamen von späteren Starts |
| `shortcut` | `src/hotkey.rs` | wartet auf Tasten, während ein anderes Programm vorn ist |
| einer je laufender Erweiterung | `exoimage-core/src/plugins/mod.rs` | liest, was die Erweiterung sagt |

Ergebnisse kommen mit `slint::invoke_from_event_loop` zurück. `in_thread(ui, work, then)` erledigt alles: `work` läuft neben dem Fenster, `then` bekommt das Fenster und das Ergebnis.

```rust
in_thread(
    ui,
    move || read_something_slow(&path),             // another thread: no window, no state here
    |ui, result| ui.set_info_text(result.into()),   // the thread of the window again
);
```

Bis `then` läuft, ist der Benutzer vielleicht schon bei einem anderen Bild. Vergleichen Sie also zuerst, ob das Ergebnis noch zu dem gehört, was auf dem Bildschirm ist.

Schleifen über alle Pixel werden zeilenweise auf die Prozessorkerne verteilt (`par_rows` in `crates/exoimage-core/src/pixels.rs`).

## Wie eine Änderung am Bild funktioniert

Als Beispiel das Drehen nach links:

1. Menüeintrag, Schaltfläche und Taste in `ui/main.slint` rufen alle den Callback `edit-op` mit dem Namen `"rotate-left"` auf.
2. `connect_callbacks` in `src/app.rs` macht aus dem Namen `EditOp::Rotate270` und übergibt es an `edit(ui, |history| history.push(...))`.
3. `edit` legt einen `EditState` an, falls es noch keinen gibt, fügt den Schritt hinzu, erzeugt die kleineren Kopien neu und zeichnet.
4. Die Arbeit an den Pixeln macht `apply` in `src/edit/ops.rs`: altes Bild hinein, neues Bild heraus.

**Rückgängig** nimmt den letzten Schritt von der Liste und spielt die übrigen vom Original aus neu ab. So braucht nicht jeder Schritt eine Kopie des Bildes.

**Speichern** (`save` in `src/app.rs`) prüft, ob ein JPEG nur gedreht, gespiegelt oder zugeschnitten wurde. Dann ordnet `src/image_io/jpeg_lossless.rs` dessen Blöcke um, ohne sie zu entpacken. Alles andere geht über `image_io/save.rs`: im Speicher packen, die Kameradaten wieder einsetzen, neben die Datei schreiben und in einem Schritt an die Stelle der alten setzen.

**Bevor etwas verloren geht**, führt jeder Weg hinaus über `guarded(ui, AfterAsk::...)`. Gibt es ungespeicherte Änderungen, fragt die Funktion zuerst und tut nach der Antwort, was gewünscht war.

## Wie eine Erweiterung ausgeführt wird

1. Beim Start sucht `exoimage-core/src/plugins/` nach Ordnern mit einer `plugin.toml`; wo, das sagt `src/plugins.rs`.
2. `src/app/plugins.rs` macht aus ihren Aktionen Menüeinträge.
3. Aus einem Klick wird ein `Job`: welche Aktion, das Bild oder ein Teil davon, die Werte aus den Einstellungen.
4. Ist die Erweiterung ein eigenes Programm, kommt das Bild in einen Speicher, den beide sehen (`shared_memory.rs`). Aufträge und Antworten gehen als je eine Zeile JSON durch ihre Eingabe und Ausgabe (`messages.rs`). Eine Erweiterung, die eine Bibliothek ist, wird direkt aufgerufen.
5. Die `Answer` ist ein Bild, ein Text oder nichts. Aus einem Bild wird ein Schritt in der Liste der Änderungen, wie bei jeder anderen Änderung.

Stürzt eine Erweiterung ab, die ein eigenes Programm ist, läuft der Betrachter weiter. Eine Erweiterung mit `keep_running` bleibt nach ihrer Arbeit noch eine Weile, damit ein großes Modell nicht jedes Mal neu geladen werden muss.

Dokumente, Videos und Bilder mit Ebenen verwenden dieselben Erweiterungen, sprechen mit ihnen aber auf eigene Weise: `src/documents.rs`, `src/video.rs`, `src/layers.rs`.

## Wo Sie anfangen

| Ich möchte … | Fangen Sie hier an |
|---|---|
| … eine **Änderung am Bild** hinzufügen | ein neues `EditOp` in `src/edit/ops.rs` und seine Arbeit in `apply`; dann Eintrag und Callback in `ui/main.slint` und die Funktion in `src/app.rs`, wie beim Drehen |
| … einen **Schritt für viele Bilder** hinzufügen | `StepKind` in `src/batch/steps.rs`, seine Felder in `ui/batch_steps.slint`, sein Name auf der Befehlszeile in `src/batch/cli.rs` |
| … eine **neue Art von Datei** lesen | im Programm: `FileFormat` und `load.rs` in `image_io/`, eine eigene Datei neben `heic.rs` und die Endungen in `filetypes.rs`. Ohne das Programm zu ändern: eine Erweiterung mit einem Teil `[pictures]` oder `[document]` ([Eine Erweiterung schreiben](../plugins.de.md)) |
| … eine **Einstellung** hinzufügen | das Feld mit seinem üblichen Wert in `src/settings.rs`, seine Zeile in `src/app/options.rs`, sein Text in `ui/settings_text.slint` |
| … eine **Schaltfläche in der Symbolleiste** | ihr Name in `ALL` in `src/toolbar.rs`, Symbol und Text in `ui/toolbar.slint`, was sie tut in `ui/main.slint` |
| … eine **Taste** | `key-pressed` in `ui/main.slint` und die Liste der Tasten im Benutzerhandbuch |
| … eine **Leiste unter der Zeichenfläche** | `src/app/redeye.rs` ist die kleinste zum Abschauen; auch `src/app/panels.rs` muss sie kennen |
| … ändern, **wie etwas gezeichnet wird** | `redraw` in `src/app.rs`, dann `src/view/render.rs` |
| … etwas **nur für ein System** ändern | `src/platform.rs`, `src/screen.rs`, `src/screenshot/` |
| … **Einstellungsfenster, Menüs oder Skins** ändern | sie liegen in [exocommon](https://github.com/JoeSz/exocommon) und ändern sich in allen Exo-Programmen |

So finden Sie den Code zu etwas, das Sie sehen: Suchen Sie den englischen Text in `ui/`. Daneben steht der Name eines Callbacks, zum Beispiel `open-rename`. In Rust heißt derselbe `on_open_rename`.

## Alle Dateien

### `src/`: das Programm

| Datei | Was darin ist |
|---|---|
| `main.rs` | die Datei, die gestartet wird |
| `starter.rs`, `starter/window.rs` | Linux: lädt das Programm und hilft, wenn etwas fehlt; sein Fenster wird ohne Bibliotheken des Desktops gezeichnet |
| `lib.rs` | die Befehlszeile, die Arbeit ohne Fenster, die Reihenfolge beim Start |
| `app.rs` | der Zustand, das Hauptfenster, Öffnen, Blättern, Zoom, Maus und Tasten, Speichern |
| `settings.rs`, `storage.rs` | die Einstellungsdatei; die Ordner für Einstellungen und Daten |
| `folder.rs`, `tree.rs`, `thumbs.rs` | die Bilder eines Ordners; der Ordnerbaum; kleine Bilder |
| `prefetch.rs`, `memory.rs` | Laden im Voraus; wie viel Speicher noch frei ist |
| `info.rs`, `map.rs`, `described.rs` | die Daten in der Eigenschaftenleiste; die kleine Karte; was das Skript photo-describe über ein Bild weiß |
| `fileops.rs`, `clipboard.rs`, `wallpaper.rs` | Kopieren, Verschieben, Umbenennen; Zwischenablage; Hintergrundbild |
| `print.rs` | wo das Bild auf dem Papier liegt, ein PDF davon, der Druckdialog des Systems |
| `animation.rs` | Animationen erstellen und ändern |
| `pdf.rs`, `pdf/layout.rs`, `pdf/worker.rs` | Dokumente: wie sie befragt werden, wo die Seiten liegen, der Thread, der sie zeichnet |
| `documents.rs`, `video.rs`, `layers.rs` | das Gespräch mit den Erweiterungen für Dokumente, Videos und Bilder mit Ebenen |
| `hex.rs`, `hex_edit.rs` | die Bytes einer Datei und ihre Änderung |
| `sealed.rs` | verschlüsselte Bilder: nur in den Speicher entschlüsselt |
| `plugins.rs`, `downloads.rs`, `models.rs`, `shared_models.rs` | wo Erweiterungen liegen; nachgeladene Erweiterungen und Modelle; der gemeinsame Modellordner |
| `assistant.rs`, `image_editor.rs`, `model_program.rs`, `comfy_setup.rs` | Sprachmodelle und Modelle, die zeichnen: was gewählt wurde, ihre Programme starten und einrichten |
| `platform.rs`, `screen.rs`, `portal.rs`, `theme.rs` | was sich zwischen den Systemen unterscheidet: Papierkorb und Programme, der freie Teil des Bildschirms, die Dialoge von Linux, hell und dunkel |
| `single_instance.rs`, `hotkey.rs`, `integrate.rs`, `packages.rs`, `update.rs` | nur ein laufendes Programm; Tasten von überall; Startmenü; wie ein Paket installiert wird; neuere Versionen |
| `toolbar.rs`, `own_buttons.rs`, `image_browser.rs` | die Symbolleiste; Schaltflächen des Benutzers; das Programm zum Durchsehen |
| `guide.rs`, `outline.rs` | das Benutzerhandbuch als Webseite; von einer Maske zu ihrem Umriss |

### `src/app/`: eine Datei je Fenster oder Leiste

| Datei | Was sie verbindet |
|---|---|
| `menu.rs`, `toolbar.rs`, `bars.rs`, `panels.rs`, `status.rs` | Menüs, Symbolleiste, "nur das Bild", Leisten öffnen und schließen, die Seite "Status" |
| `strip.rs`, `tree.rs`, `details.rs`, `notes.rs`, `described.rs` | der Streifen, der Ordnerbaum und die Karten der Eigenschaftenleiste |
| `colours.rs`, `place.rs`, `dialogs.rs`, `tray.rs`, `skins.rs` | Farben des Monitors, Größe und Ort der Fenster, Dialoge, das Symbol neben der Uhr, Skins |
| `tone.rs`, `effects.rs`, `develop.rs`, `redeye.rs`, `clear.rs`, `straighten.rs`, `draw.rs` | die Werkzeuge, die das Bild ändern |
| `lens.rs`, `compare.rs`, `player.rs`, `vector.rs`, `subject.rs` | Lupe, zwei Bilder, Animationen, Zeichnungen, das Motiv auswählen |
| `pdf.rs`, `video.rs`, `document_ai.rs` | Dokumente, Videos, Fragen zu einem Dokument |
| `batch_window.rs`, `animation_window.rs`, `print_window.rs`, `hex_window.rs`, `secret.rs` | die Fenster für viele Bilder, Animationen, Drucken, Bytes sowie Verschlüsseln und Verstecken |
| `sealed.rs`, `editors.rs` | die Frage nach einem Passwort; andere Programme für die Datei |
| `series.rs`, `standby.rs` | Bildschirmfotos in Folge und auf Tastendruck |
| `plugins.rs`, `models.rs`, `assistant.rs`, `image_editor.rs`, `ollama.rs`, `cloud.rs` | Erweiterungen, ihre Modelle und alles mit KI |
| `options.rs`, `about.rs` | das Einstellungsfenster; "Über" |

### `src/edit/`, `src/view/`, `src/batch/`, `src/screenshot/`

| Datei | Was darin ist |
|---|---|
| `edit/ops.rs`, `edit/history.rs`, `edit/mod.rs` | die Schritte, ihre Liste, die Frage, bevor Änderungen verloren gehen |
| `edit/tone.rs`, `adjust.rs`, `enhance.rs`, `filters.rs`, `effect.rs`, `redeye.rs` | Helligkeit und Farben, das Bild verbessern, Grau und Sepia, Weichzeichnen und Schärfen, rote Augen |
| `edit/document.rs` | eine fotografierte Seite gerade machen |
| `edit/board.rs`, `drawing.rs`, `bubble.rs`, `fill.rs`, `picture.rs`, `overlay.rs`, `marks.rs` | Zeichnen: Maus, Elemente, Sprechblase, Füllen, aufgelegte Bilder, Text, der Pinsel |
| `view/state.rs`, `render.rs`, `selection.rs`, `shape.rs`, `differences.rs` | Zoom und Stelle, Zeichnen, die Auswahl und ihre Form, worin sich zwei Bilder unterscheiden |
| `batch/run.rs`, `ops.rs`, `steps.rs`, `naming.rs`, `list.rs`, `place.rs`, `cli.rs` | der Lauf, die Arbeit an einer Datei, ihre Schritte, die neuen Namen, die Liste, dass eine Datei nicht für zwei gehalten wird, die Befehlszeile |
| `screenshot/mod.rs`, `series.rs` | welcher Weg genommen wird; nummerierte Bilder in Folge |
| `screenshot/kwin.rs`, `kscreen.rs`, `spectacle.rs`, `other.rs`, `windows.rs`, `macos.rs`, `area.rs`, `area_window.rs` | die Wege der einzelnen Systeme; einen Bereich wählen unter Windows |
| `image_io/jpeg_lossless.rs` | JPEG-Dateien verlustfrei drehen und zuschneiden |

### `crates/`: gemeinsam mit anderen Programmen

| Datei | Was darin ist |
|---|---|
| `exoimage-core/src/image_io/load.rs`, `save.rs` | ein Bild lesen und schreiben |
| `image_io/heic.rs`, `jxl.rs`, `svg.rs`, `layers.rs`, `anim.rs`, `anim_write.rs` und `raw.rs` | die Formate mit einem eigenen Weg |
| `image_io/metadata.rs`, `details.rs`, `exif_fields.rs`, `exif_write.rs`, `meta_edit.rs`, `resolution.rs` | Kameradaten: behalten, zeigen, ändern, entfernen |
| `image_io/notes.rs`, `xmp.rs`, `iptc.rs` | Titel, Beschreibung, Stichwörter und Bewertung |
| `image_io/opened.rs` | ob eine Datei von der Platte gelesen wird oder, wenn sie verschlüsselt war, aus dem Speicher |
| `colour.rs`, `filetypes.rs`, `fonts.rs`, `small.rs`, `pixels.rs`, `memory.rs` | Farbprofile, Dateitypen, Schriften, kleine Bilder, Hilfsfunktionen |
| `plugins/mod.rs`, `messages.rs`, `models.rs`, `shared_memory.rs` | Erweiterungen finden und ausführen, ihre Nachrichten, ihre Modelle, der gemeinsame Speicher |
| `setup/` | Ollama herunterladen und starten |
| `test_fixtures.rs` | Bilder, die die Tests für sich selbst zeichnen |
| `layered/` | Photoshop (`psd.rs`), Krita und OpenRaster (`zipped.rs`), GIMP (`gimp.rs`, `blend.rs`) |

### `plugins/`

Jeder Ordner hat eine `plugin.toml`, die sagt, was die Erweiterung kann, und eine `main.rs` mit dem Gespräch. Was jede tut: [Für Entwickler](de.md#eine-erste-erweiterung). Drei Dinge sind nicht offensichtlich:

- `document-host` ist keine Erweiterung, sondern der gemeinsame Teil von `pdf-djvu` und `text-documents`.
- `cloud-services` wird aus den Quellen von `ai-assistant` und `ai-image-edit` gebaut. Nur die zwei Dateien mit `limits` im Namen sind seine eigenen; sie sagen, wohin sich eine Erweiterung verbinden darf. So steckt in den Erweiterungen für diesen Computer keine einzige Adresse im Internet.
- `example-program` und `example-library` tun dasselbe auf die zwei möglichen Arten.

### `ui/`

`main.slint` ist das Hauptfenster und mit Abstand die größte Datei: Menüs, Symbolleiste, Zeichenfläche, Tasten. In `tr.slint` stehen die Texte, die Rust verwendet, und die Farben. `settings_window.slint` enthält nur, was der Betrachter zum gemeinsamen Einstellungsfenster hinzufügt. Jede andere Datei ist ein Fenster, eine Leiste oder eine Karte und heißt wie ihr Gegenstück in `src/app/`, wenn es eines gibt; ihre ersten Zeilen sagen es.

### Der Rest

| Wo | Was |
|---|---|
| `build.rs` | macht aus `ui/` Rust-Code, baut die Übersetzungen ein, übersetzt die wenigen Zeilen C++ für Qt, fügt unter Windows das Symbol und die Beschreibung der exe hinzu (`build_windows.rs`, auch für die Erweiterungen) |
| `lang/` | die Übersetzungen |
| `tools/` | das Programm für jedes System verpacken |
| `tests/fixtures/` | Antworten des KDE-Desktops für die Tests (Anordnungen von Monitoren) |
| `.github/workflows/build.yml` | Tests und Pakete für alle Systeme |
