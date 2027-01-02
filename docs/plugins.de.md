# Eine Erweiterung schreiben

[English](plugins.md) · [Magyar](plugins.hu.md) · Deutsch

Ein kürzerer Einstieg mit einem kleinen fertigen Beispiel: [Eine erste Erweiterung](developer/de.md#eine-erste-erweiterung).

Eine Erweiterung fügt Einträge in **Werkzeuge → Erweiterungen** hinzu. Sie ist ein Ordner mit einer Datei `plugin.toml` und einem Programm oder einer Bibliothek. Der
Bildbetrachter sucht solche Ordner in `plugins` neben seiner Einstellungsdatei (**Einstellungen → Erweiterungen → Ordner öffnen**) und in `plugins` neben dem Programm. Jede Erweiterung ist aus, bis
der Benutzer sie einschaltet; nur die eigenen dieses Projekts sind von Anfang an eingeschaltet: Videoplayer, KI-Bildwerkzeuge, KI-Assistent, KI-Bildbearbeitung, Verschlüsseln und Verstecken, PDF und DjVu, Photoshop, Krita und GIMP, die Cloud-Dienste und die
Textdokumente, deren Programm auf Knopfdruck nach `plugins/text-documents/downloaded` geladen wird.

Es gibt zwei Arten:

| | `program` | `library` |
|---|---|---|
| Was es ist | ein eigenes Programm | eine `.so`, `.dll` oder `.dylib`, die in den Bildbetrachter geladen wird |
| Bekommt das Bild | in Speicher, den beide sehen (eine Kopie) | als Adresse der Pixel (keine Kopie) |
| Bei einem Absturz | schlägt nur die Aktion fehl | schließt sich auch der Bildbetrachter |
| Sprachen | jede | jede mit einer C-Schnittstelle |

Die beiden Beispiele im Ordner [plugins](../plugins) (`example-program`, `example-library`) tun dasselbe, eines von jeder Art. Jedes ist eine einzige Quelldatei. Das erste kommt mit dem Programm: **Einstellungen → Erweiterungen → Beispiel-Erweiterung**, ausgeschaltet, bis Sie es einschalten.

## plugin.toml

```toml
api = 2                     # bei einem Programm; eine Bibliothek hat api = 1
type = "program"            # oder "library"
name = "Image upscaler"
version = "0.1.0"
file = "image-upscaler"     # .exe, .so, .dll oder .dylib kommt je nach System hinzu
keep_running = true         # nur bei einem Programm: bleibt für die nächste Aktion, ohne Arbeit höchstens fünf Minuten

[[action]]
id = "upscale-4x"
label = "Enlarge 4x"        # der Text im Menü
input = "image"             # oder "selection" (der ausgewählte Teil, sonst das ganze Bild), "path" (nur der Dateiname) oder "marked"
output = "image"            # oder "text", "none"; "data": etwas für den Bildbetrachter selbst, die Aktion steht nicht im Menü
```

Der Bildbetrachter hängt an `file` die Endung des Systems an, dieselbe `plugin.toml` gilt also überall, aber das Programm oder die Bibliothek muss für
jedes System gebaut werden. Bieten Sie je System ein Archiv an und nennen Sie das System darin, wie es dieses Projekt tut: `NAME-linux-x86_64.zip`, `NAME-windows-x86_64.zip`,
`NAME-macos-arm64.zip`, `NAME-macos-x86_64.zip`. Fehlt die Datei für ein System, sagt **Einstellungen → Erweiterungen** das und startet sie nicht.

Bei `input = "marked"` öffnet der Bildbetrachter zuerst eine Leiste, in der der Benutzer etwas übermalt. Die Erweiterung bekommt dann 4 Kanäle, und der vierte ist 0, wo der Benutzer
gemalt hat, sonst überall 255; das Ergebnis hat dieselbe Größe, sein vierter Kanal wird nicht verwendet.

Ein Bild als Ergebnis wird ein Schritt, der sich rückgängig machen lässt. Bei `input = "selection"` kommt ein Ergebnis gleicher Größe an seine Stelle im
Bild zurück. Ist bis dahin ein anderes Bild geöffnet, öffnet sich das Ergebnis in einem neuen Fenster. Ein Text wird in einem eigenen Fenster gezeigt.

## Pixel

Ein Byte je Farbe, 3 (Rot, Grün, Blau) oder 4 (und Alpha) je Pixel, die erste Zeile oben. Auch ein Ergebnis darf 3 oder 4 haben. Bilder mit
16 Bit oder in Grau werden vorher umgewandelt.

## Eine Bibliothek

Die beiden Funktionen und die Strukturen stehen in [exoimageviewer_plugin.h](exoimageviewer_plugin.h). Der Bildbetrachter ruft sie in einem eigenen Thread auf, eine
Aktion nach der anderen.

## Ein Programm

Es liest Nachrichten von seiner Standardeingabe und schreibt Nachrichten in seine Standardausgabe. Eine Nachricht ist eine Zeile mit einem JSON-Objekt, ihre Art steht im
Feld `type`:

```json
{"type":"progress","value":0.5}
```

- Immer UTF-8, auch unter Windows (Python: `sys.stdin.reconfigure(encoding="utf-8")`, ebenso für `stdout`). Kein Zeilenumbruch innerhalb einer Nachricht.
- Schicken Sie jede Zeile sofort ab (flush).
- Beide Seiten übergehen eine Art und ein Feld, das sie nicht kennen: Eine spätere Version sagt vielleicht mehr.
- Eine Zeile, die kein JSON-Objekt ist, stört nichts, der Bildbetrachter schreibt sie in seine eigene Fehlerausgabe. Für Ihre Notizen gibt es die Standardfehlerausgabe.
- Ganze Zahlen über 2^53 gehen als Text, weil manche Sprachen sie runden.

| Vom Bildbetrachter | |
|---|---|
| `run` | tu das: `action` (ihre `id`), `path` (die Datei, leer bei einem noch nicht gespeicherten Bild), `memory`, `width`, `height`, `channels` (das Bild; nicht bei `input = "path"`), `settings` (Texte nach Namen, nur bei einer Erweiterung mit Modellen) |
| `memory` | die Antwort auf `image`: Schreib das Ergebnis in den Speicher `name` |
| `cancel` | das Ergebnis wird nicht mehr gebraucht; nach fünf Sekunden wird das Programm beendet |

| Vom Programm | |
|---|---|
| `progress` | `value` von 0 bis 1 |
| `image` | bittet um Speicher für das Ergebnis: `width`, `height`, `channels` |
| `text` | `text`: ein Ergebnis, das der Benutzer liest |
| `data` | `data`: ein Ergebnis für den Bildbetrachter selbst, beliebiges JSON |
| `done` | alles ist geschrieben |
| `failed` | `reason`, wird dem Benutzer gezeigt; mit `gigabytes` (einer Zahl): so viel Speicher müsste frei sein |
| `cancelled` | nach `cancel` |

Ein ganzes Gespräch, die Zeilen des Programms mit `<`:

```
> {"type":"run","action":"negative","memory":"/proc/1234/fd/17","width":800,"height":600,"channels":3,"path":"/home/me/a.jpg"}
< {"type":"progress","value":0.5}
< {"type":"image","width":800,"height":600,"channels":3}
> {"type":"memory","name":"/proc/1234/fd/18"}
< {"type":"done"}
```

Endet die Eingabe, braucht der Bildbetrachter das Programm nicht mehr: Es beendet sich von selbst.

Unter Linux kann ein Dateiname aus Bytes bestehen, die kein UTF-8 sind. Dann taugt `path` nur zum Anzeigen, und daneben steht `path_bytes`, die Bytes als Liste von Zahlen:
`"path":"/a/\ufffd.jpg","path_bytes":[47,97,47,233,46,106,112,103]`.

Ein Programm in Python, das die Größe des Bildes als Text ausgibt (Linux und macOS: mit `#!/usr/bin/env python3` in der ersten Zeile kann es selbst die `file` sein):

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

Die Zeilen eines Bildes folgen lückenlos aufeinander (`width * channels` Bytes). So öffnet man den Speicher:

- **Linux:** Der Name ist ein Pfad wie `/proc/1234/fd/17`: als Datei öffnen, dann einblenden oder lesen.
- **Windows:** der Name einer Dateizuordnung: `OpenFileMapping` und `MapViewOfFile` (in Python `mmap.mmap(-1, length, tagname=name)`).
- **macOS:** der Name für `shm_open`, dann `mmap`.

## Texte in anderen Sprachen

`name` und `label` sind englisch. Für Deutsch und Ungarisch kann neben `name` stehen: `names = { de = "…", hu = "…" }` (auch bei einem Modell), und neben `label`: `labels`.

## Modelle

Dateien, die zu groß sind, um mit der Erweiterung zu kommen, nennt die `plugin.toml`. Der Bildbetrachter listet sie unter **Einstellungen → Erweiterungen** auf, lädt sie, wenn der Benutzer
die Schaltfläche drückt, vergleicht die Prüfsumme und entfernt sie auf Wunsch. Die Aktionen einer solchen Erweiterung stehen im Menü **Bild → KI**, jede nur, wenn alle Modelle da sind, die sie braucht (`needs`).

```toml
[[action]]
id = "upscale-2"
label = "Enlarge 2×"
needs = ["upscale"]         # ids von Modellen

[[model]]
id = "upscale"
name = "Enlarge"
license = "BSD-3-Clause"
page = "https://example.org"    # zum Nachlesen
engine = false              # true: was die Modelle ausführt; wird mit dem ersten geladen, und jede Aktion braucht es

[[model.file]]
name = "upscale.onnx"       # sein Platz im Ordner der Modelle dieser Erweiterung
address = "https://example.org/v1/upscale.onnx"
size = 4866396              # Bytes der fertigen Datei und ihre SHA-256
sha256 = "924ebad6532777303582d4ce7811849b88869231a3ae7093e0f21200249df8d5"
system = "linux-x86_64"     # nur, wenn die Datei für ein System ist: "windows-x86_64", "macos-aarch64" …
part = { at = 2654, size = 7205021 }    # nur, wenn sie eine Datei in einer .zip ist: wo ihre gepackten Bytes liegen
```

Ein Programm mit Modellen bekommt mit jedem `run` diese `settings`:

| | |
|---|---|
| `models` | der Ordner mit den Dateien |
| `device` | `graphics` oder `processor`: was der Benutzer möchte |

und darf vor `done` sagen: `{"type":"used","device":"graphics","reason":""}` (oder `processor`): Die Statusleiste zeigt es dem Benutzer (`reason`: warum es nicht die Grafikkarte war, darf
leer sein).

## Ein Player

Ein Programm kann auch Dateien zeigen, die der Bildbetrachter nicht kennt. Es hat dann statt einer `[[action]]` (oder zusätzlich) einen Teil `[player]`. Bisher gibt es nur einen,
[plugins/video-player](../plugins/video-player), und die Namen der Eigenschaften unten sind die von mpv. Dieser Teil kann sich mit einer neuen
Version des Bildbetrachters noch ändern.

```toml
[player]
types = ["mp4", "mkv"]      # Endungen der Dateinamen

[player.library]            # nur, wenn er eine des Systems braucht: Der Bildbetrachter sucht sie und sagt unter Einstellungen → Status, wenn sie fehlt
name = "mpv"
linux = "libmpv.so.2"
windows = "libmpv-2.dll"
macos = "libmpv.2.dylib"
```

Der Bildbetrachter startet das Programm mit dem Ort der Bibliothek (leer, wenn es keine braucht):

| Start | |
|---|---|
| `play` Bibliothek | bleibt und spricht wie unten beschrieben |
| `still` Bibliothek Seite Datei | sagt `{"type":"picture","width":320,"height":180}`, schreibt nach dieser Zeile die Pixel (je 4 Bytes, nicht größer als `Seite`) und endet |
| `version` Bibliothek | sagt `{"type":"version","text":"…"}` und endet |

Nachrichten wie oben:

| Vom Bildbetrachter | |
|---|---|
| `open` | eine andere Datei: `path` (und `path_bytes`, siehe oben) |
| `close` | keine Datei mehr |
| `picture` | zeichne ab jetzt in diesen Speicher (`memory`): zwei Bilder von `width` × `height`, hintereinander, 4 Bytes je Pixel; `number` ist im Folgenden der Name dieses Speichers |
| `taken` | das Bild an der Stelle `place` (0 oder 1) des Speichers mit dieser `number` wurde gezeigt, sie ist wieder frei |
| `grab` | schreib das gerade sichtbare Bild in diesen Speicher (`memory`), in dieser `width` und `height` |
| `set` | `property`, `value` (ein Text): `pause`, `volume`, `mute`, `aid`, `sid` … |
| `do` | `command`, eine Liste von Texten: `["seek","10","relative+exact"]`, `["frame-step"]` … |

| Vom Programm | |
|---|---|
| `opened` | `path` |
| `failed` | `path`, `reason` |
| `shown` | das erste Bild ist da, oder das nach einem `seek` |
| `is` | `property`, `value` (ein Text): `time-pos`, `duration`, `pause`, `eof-reached`, `dwidth`, `dheight`, `track-list` … |
| `ready` | der Speicher mit dieser `number` ist geöffnet |
| `frame` | ein Bild ist gezeichnet: `number`, `place` |
| `grabbed` | `done`: true oder false |
| `error` | `reason`: Es kann nicht weitergehen |

## Ein Dokument

Ein Programm kann Dateien Seite für Seite zeigen. Es hat dann einen Teil `[document]`:

```toml
[document]
types = ["pdf", "djvu"]     # Endungen der Dateinamen; der Bildbetrachter muss den Typ kennen (crates/exoimage-core/src/filetypes.rs)
```

Die Bibliothek [plugins/document-host](../plugins/document-host) führt das ganze Gespräch unten: Eine Erweiterung in Rust gibt ihr nur eine Funktion, die eine Datei öffnet und
die Größen der Seiten, Teile einer Seite als Pixel und den Text einer Seite liefert. [plugins/pdf-djvu](../plugins/pdf-djvu) und
[plugins/text-documents](../plugins/text-documents) sind damit gemacht.

Der Bildbetrachter startet das Programm einmal, ohne Parameter, und öffnet alle Dateien darin. Nachrichten wie oben. `id` ist eine Zahl, die der Bildbetrachter einer geöffneten Datei gibt:

| Vom Bildbetrachter | |
|---|---|
| `open` | `id`, `path` (und `path_bytes`, siehe oben), `password` (zuerst leer) |
| `draw` | `id`, `memory`, `length` (des Speichers), `page`, `page_width`, `page_height`, `x`, `y`, `width`, `height`: Die Seite ist so groß in Pixeln; zeichne den Teil ab `x`, `y` in diesen Speicher, 4 Bytes je Pixel, auf Weiß |
| `text` | `id`, `page` |
| `close` | `id` |

| Vom Programm | |
|---|---|
| `opened` | `id`, `title`, `author`, `pages`: Breite und Höhe jeder Seite in Punkt, `[[595,842],[595,842]]` |
| `refused` | `id`, `reason` (`password`, `encryption`, `too-large`, `damaged` oder `io` mit der Meldung in `detail`) |
| `drawn` | `id`, `done`: true oder false |
| `text` | `id`, `text`; `null`: Die Seite hat keinen eigenen Text |

Seiten zählen ab 0. Die Dateien sind unabhängig voneinander: Eine lange darf eine andere nicht warten lassen. Das Programm beendet sich von selbst, wenn es einige Minuten nichts zu
tun hatte; der Bildbetrachter startet es wieder.

## Bilder anderer Formate

Ein Programm kann Dateien lesen, die der Betrachter nicht kennt, und das Bild liefern. Dafür hat es einen Teil `[pictures]`:

```toml
[pictures]
types = ["psd", "kra", "xcf"]   # Endungen der Dateinamen
```

Bisher gibt es eines, [plugins/layered-pictures](../plugins/layered-pictures), und der Betrachter fragt es bei genau diesen Dateien: Photoshop, Krita, OpenRaster
und GIMP. Überall, wo ein Bild geladen wird (Fenster, Vorschaubilder, Stapelverarbeitung), kommt es von dort; ohne die Erweiterung werden solche Dateien in einem Ordner ausgelassen.

Das Gespräch ist das einer Aktion: `run` mit `action = "picture"` und dem `path`, ohne Bild. Das Programm antwortet mit `image`, schreibt die Pixel in den
Speicher, den es bekommt, und meldet `done`; oder `failed` mit einem `reason`. Zwei weitere Nachrichten sind möglich:

| Vom Programm | |
|---|---|
| `deep-image` | statt `image`: 16 Bit pro Farbe, je zwei Bytes, das niedrigere zuerst |
| `profile` | `data`: das Farbprofil (ICC) dieser Pixel als Base64, vor `done` |

War die Datei verschlüsselt, liegt sie nur im Arbeitsspeicher und darf auf keinen Datenträger: Dann ist `path` leer, und in den `settings` stehen `content` (der Name
eines Speichers mit der Datei) und `length` (ihre Bytes).
