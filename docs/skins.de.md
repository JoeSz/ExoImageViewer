# Einen Skin erstellen

[English](skins.md) · [Magyar](skins.hu.md) · Deutsch

Ein Skin ändert die Farben und die Symbole des Programms. Er ist ein Ordner mit einer Datei `skin.toml` und, wenn Sie möchten, einem Ordner `icons`. Es steckt kein
Programm darin, nur Farben und Bilder. ExoImageViewer, ExoImageBrowser und ExoMotion lesen dasselbe Format, ein Skin funktioniert also in allen dreien.

![Vier der siebzehn Skins](guide/pictures/skins-de.webp)

Das Programm sucht solche Ordner in `skins` neben seiner Einstellungsdatei (**Einstellungen → Darstellung → Ordner öffnen**) und in `skins` neben dem Programm. Gibt es
in beiden einen Ordner mit demselben Namen, gilt der neben der Einstellungsdatei. Gewählt wird der Skin unter **Einstellungen → Darstellung**.

```
skins/
  midnight/
    skin.toml
    icons/
      document-open.svg
      zoom-in.svg
```

### Oder eine einzige ZIP-Datei

`skins/midnight.zip` wirkt wie der Ordner `skins/midnight`: Packen Sie `skin.toml` und `icons` in eine ZIP-Datei und geben Sie diese eine Datei weiter. Niemand muss sie
entpacken, das Programm liest sie, wie sie ist, und schreibt nichts auf die Festplatte. Die Dateien dürfen ganz oben in der ZIP-Datei liegen oder alle in einem Ordner.
Liegt daneben ein Ordner mit demselben Namen, gilt der Ordner. Solange Sie einen Skin erstellen oder ändern, arbeiten Sie also im Ordner.
Eine ZIP-Datei darf bis zu 64 MB groß sein und kein Passwort haben.

## skin.toml

```toml
api = 1
name = "Midnight"
names = { hu = "Éjkék", de = "Nachtblau" }   # der Name in anderen Sprachen

[dark]                    # bei dunklem System; [light] bei hellem
window = "#141a26"        # der Hintergrund der Fenster
text   = "#e6ebf5"
field  = "#0e131c"        # Listen und Textfelder
button = "#1f2838"        # Schaltflächen und erhabene Bereiche
accent = "#4c8dff"        # was ausgewählt ist, Links
border = "#2b3547"
canvas = "#0a0e15"        # um das Bild oder das Video herum

[icons]
one-color = true          # alle Symbole des Skins werden in der Textfarbe gezeichnet
```

- **Alles außer `api` und `name` kann fehlen.** Eine fehlende Farbe oder ein fehlendes Symbol bleibt wie ohne Skin.
- Mit `[light]` und `[dark]` folgt das Programm seiner Einstellung „Farben des Programms“. Gibt es nur eines davon, gilt immer dieses.
- Fehlen beide, ändert der Skin nur Symbole.
- Ein blasser `accent` ist kein Problem: Wo er die Farbe eines Textes ist, macht das Programm ihn dunkler (oder heller), bis er lesbar ist.
- Farben schreibt man `#rrggbb`. Der Text auf `accent` ist schwarz oder weiß, je nachdem, was besser lesbar ist.
- Hat der Benutzer eine eigene Farbe um das Bild herum gewählt, gilt diese und nicht `canvas`.
- Der Benutzer kann in den Einstellungen jede Farbe ändern, getrennt für die helle und die dunkle Darstellung. Das steht in den Einstellungen des
  Programms, `[own-colors."midnight".dark]` mit denselben Namen wie hier, und wird nie in den Skin geschrieben.
- Einen unbekannten Schlüssel übergeht das Programm. Ein Skin mit zu neuer `api` wird nicht verwendet, und die Einstellungen sagen das.

Unter Linux bekommen auch Schaltflächen, Felder und Menüs die Farben des Skins. Unter Windows und macOS behalten sie die hellen oder dunklen Farben des Systems,
alles andere bekommt die des Skins.

## Symbole

Jedes Symbol ist eine eigene SVG-Datei in `icons`, höchstens 1 MB groß. **Der Name der Datei bestimmt, welches Symbol sie ersetzt.** Fehlt eine Datei oder ist
sie beschädigt, macht das nichts: Das Programm nimmt sein eigenes Symbol.

**Die Symbole eines Linux-Symbolsatzes (Papirus, Breeze, Adwaita …) lassen sich unverändert kopieren**, das Programm kennt ihre üblichen Namen:

- Kopieren Sie die Dateien selbst, ohne Ordner. Die Sätze haben für jede Größe einen Ordner; 22 oder 24 ist richtig: `cp -L /usr/share/icons/Papirus/22x22/actions/*.svg icons/`,
  Ordner und Laufwerke liegen in `places` und `devices`. `-L` kopiert die Bilder und nicht die Verweise, die viele davon nur sind.
- Dateien, die das Programm nicht kennt, schaden nicht.
- Sind alle Symbole des Satzes grau, schreiben Sie `one-color = true`, sonst sind sie in dunklen Fenstern kaum zu sehen.
- Ein Name darf auf `-symbolic` enden, wie bei GNOME. Gibt es beide, gilt der ohne.
- Achten Sie auf die Lizenz des Satzes, wenn Sie den Skin weitergeben, und schreiben Sie seinen Namen und seine Lizenz in eine Datei `LICENSE.txt` neben `skin.toml`.

Die Symbole werden zwischen 16 und 48 Pixeln groß gezeigt. Zeichnen Sie sie also auf ein Quadrat von 24 oder 32 und lassen Sie kleine Einzelheiten weg.

Mit `one-color = true` zählt nur die Form der Symbole: Sie werden in der Textfarbe gezeichnet, hell auf dunkel und dunkel auf hell. Die eigenen Symbole des
Programms, die es nimmt, wo der Skin keine hat, behalten ihre Farben.

Die Symbole von ExoImageViewer:

| Datei (ohne `.svg`) | Wo | Geht auch |
|---|---|---|
| `batch` | Stapelverarbeitung | |
| `color-picker` | Farbpipette | `color-select` |
| `document-edit` | in anderem Programm bearbeiten; einen Text ändern | |
| `document-open` | öffnen | |
| `document-print` | drucken | |
| `document-save` | speichern | |
| `document-save-as` | speichern unter | |
| `draw-area` | Zeichnen: einen Teil entfernen | `select-rectangular` |
| `draw-arrow` | Zeichnen: Pfeil | |
| `draw-bubble` | Zeichnen: Sprechblase | `edit-comment` |
| `draw-ellipse` | Zeichnen: Ellipse | |
| `draw-eraser` | Zeichnen: Radierer | |
| `draw-fill` | Zeichnen: Füllen | `fill-color`, `color-fill` |
| `draw-line` | Zeichnen: Linie | |
| `draw-marker` | Zeichnen: Textmarker | `draw-highlight` |
| `draw-number` | Zeichnen: Nummer | |
| `draw-pen` | Zeichnen: Stift | `draw-freehand` |
| `draw-picture` | Zeichnen: Bild einfügen | `insert-image` |
| `draw-rect` | Zeichnen: Rechteck | `draw-rectangle` |
| `draw-redact` | Zeichnen: deckender Balken | |
| `draw-select` | Zeichnen: auswählen und bewegen | `tool-pointer`, `cursor-arrow` |
| `draw-text` | Zeichnen: Text | `insert-text` |
| `drive` | ein Laufwerk im Ordnerbaum | `drive-harddisk` |
| `edit-delete` | entfernen | |
| `edit-redo` | wiederholen | |
| `edit-undo` | rückgängig | |
| `folder` | ein Ordner im Ordnerbaum | |
| `folder-favorite` | ein Lieblingsordner | `folder-favorites`, `folder-bookmark` |
| `folder-home` | der persönliche Ordner | `user-home`, `go-home` |
| `folder-pictures` | der Bilderordner | |
| `folder-tree` | Ordnerbaum zeigen | `view-list-tree`, `view-sidetree` |
| `go-next` | nächstes Bild | |
| `go-previous` | vorheriges Bild | |
| `image-draw` | auf das Bild zeichnen | `draw-brush` |
| `magnifier` | Lupe | `edit-find` |
| `state-no` | etwas fehlt (ein rotes Kreuz) | |
| `object-flip-horizontal` | horizontal spiegeln | |
| `object-flip-vertical` | vertikal spiegeln | |
| `object-rotate-left` | nach links drehen | |
| `object-rotate-right` | nach rechts drehen | |
| `only-picture` | nur das Bild, ohne Leisten | `image-x-generic` |
| `open-picture` | das große Bild der Startseite | |
| `pencil` | eine eigene Schaltfläche ändern | `edit-rename` |
| `place-here` | KI: auf diesem Computer (grün) | |
| `place-internet` | KI: im Internet (orange) | |
| `place-network` | KI: im eigenen Netzwerk (blau) | |
| `program` | eine eigene Schaltfläche ohne Bild | `application-x-executable`, `system-run` |
| `screenshot-all-monitors` | Bildschirmfoto | `applets-screenshooter`, `camera-photo` |
| `select-shape` | Form der Auswahl | `edit-select-lasso` |
| `settings` | Einstellungen | `settings-configure`, `configure`, `preferences-system` |
| `show-menubar` | Menüleiste zeigen | `application-menu`, `show-menu`, `open-menu` |
| `sidebar` | Seitenleiste | `sidebar-show-right`, `view-right-pane` |
| `thumbnail-strip` | Bilderleiste | `view-preview` |
| `transform-crop` | zuschneiden | `image-crop` |
| `transform-rotate` | Feindrehung | |
| `transform-scale` | Größe ändern | `image-resize` |
| `view-compare` | zwei Bilder vergleichen | `view-split-left-right`, `view-dual` |
| `view-fullscreen` | Vollbild | |
| `view-refresh` | aktualisieren | |
| `state-yes` | etwas ist da (ein grüner Haken) | |
| `zoom-fit-best` | an Fenster anpassen | |
| `zoom-fit-width` | an Breite anpassen | |
| `zoom-in` | vergrößern | |
| `zoom-original` | Originalgröße | |
| `zoom-out` | verkleinern | |

ExoImageBrowser und ExoMotion haben außerdem diese (und teilen viele der obigen: `folder`, `settings`, `edit-undo`, `document-open` …):

| Datei (ohne `.svg`) | Wo | Programm | Übliche andere Namen |
|---|---|---|---|
| `edit-find` | Suche | Browser | `system-search`, `search` |
| `folder-new` | neuer Ordner | Browser | `folder-add` |
| `folder-subfolders` | mit den Unterordnern | Browser | `view-list-tree`, `folder-open` |
| `go-up` | ein Ordner nach oben | Browser | |
| `journal` | Protokoll: was getan wurde | Browser | `view-history`, `document-open-recent` |
| `list-add` | hinzufügen | Motion | `add` |
| `marked` | nur die markierten | Browser | `emblem-favorite`, `bookmark-new`, `bookmarks` |
| `quick-sort` | schnelles Sortieren | Browser | `view-task`, `mail-move`, `document-send` |
| `rating` | ein Stern der Bewertung | Browser | `starred`, `emblem-favorite`, `rating-full` |
| `rating-empty` | ein nicht vergebener Stern | Browser | `non-starred`, `rating-unrated` |
| `similar-pictures` | ähnliche Bilder | Browser | `edit-copy`, `edit-duplicate` |
| `theme-dark` | dunkle Farben | Browser | `weather-clear-night` |
| `theme-light` | helle Farben | Browser | `weather-clear` |
| `view-columns` | Bilder in Spalten | Browser | `view-column`, `view-dual`, `view-split-left-right` |
| `view-grid` | gleich große Bilder | Browser | `view-list-icons`, `view-app-grid` |
| `view-list` | Liste | Browser | `view-list-details`, `view-list-text` |
| `view-more` | Menü | Browser | `overflow-menu`, `view-more-horizontal`, `open-menu` |
| `view-panes` | zwei Bereiche | Browser | `view-split-left-right`, `view-dual` |
| `view-rows` | Bilder in Reihen | Browser | `view-list-compact`, `view-split-top-bottom` |
| `view-sort` | Reihenfolge | Browser | `view-sort-ascending`, `view-sort-descending` |
| `window-close` | schließen, wegnehmen | beide | `dialog-close`, `gtk-close` |
| `audio-volume-high` | Ton | Motion | |
| `audio-volume-muted` | stumm | Motion | |
| `audio-x-generic` | eine Datei ohne Bild | Motion | `folder-music` |
| `media-playback-pause` | Pause | Motion | |
| `media-playback-start` | abspielen | Motion | |
| `media-playback-stop` | anhalten | Motion | |
| `media-playlist-repeat` | alle wiederholen | Motion | |
| `media-playlist-repeat-song` | eine wiederholen | Motion | `media-playlist-repeat-one`, `media-repeat-single` |
| `media-playlist-shuffle` | mischen | Motion | |
| `media-record` | aufnehmen | Motion | |
| `media-seek-backward` | ein Stück zurück | Motion | |
| `media-seek-forward` | ein Stück vor | Motion | |
| `media-skip-backward` | vorige Datei | Motion | |
| `media-skip-forward` | nächste Datei | Motion | |
| `view-media-playlist` | die Liste der Dateien | Motion | `playlist`, `media-playlist-append`, `amarok_playlist` |

`place-here`, `place-network`, `place-internet`, `state-yes` und `state-no` sagen etwas mit ihrer Farbe, ein Skin mit `one-color = true` sollte sie also weglassen.
Das Logo des Programms wird nicht ersetzt.

## Ausprobieren

1. **Einstellungen → Darstellung → Ordner öffnen**, und legen Sie dort einen Ordner mit eigenem Namen an. (Eine Aktualisierung ersetzt die mitgelieferten Skins,
   ändern Sie also eine Kopie davon.)
2. **Erneut prüfen** liest die Liste und den gewählten Skin neu, auch nachdem Sie eine Datei geändert haben.
3. Stimmt etwas in `skin.toml` nicht, steht der Grund unter der Liste.
