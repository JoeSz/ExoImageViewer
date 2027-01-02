# Writing a plugin

English · [Magyar](plugins.hu.md) · [Deutsch](plugins.de.md)

A shorter beginning, with a small finished example: [A first plugin](developer/en.md#a-first-plugin).

A plugin adds entries to **Tools → Plugins**. It is a folder with a file `plugin.toml` and a program or a library. The viewer looks for such
folders in `plugins` beside its settings file (**Settings → Plugins → Open folder**) and in `plugins` beside the program. Every plugin is off until
the user switches it on; only those of this project are on from the start: the video player, the AI image tools, the AI assistant, the AI image editor, the one that encrypts and hides files, PDF and DjVu, Photoshop, Krita and GIMP, the services in the internet, and the text documents,
whose program is loaded into `plugins/text-documents/downloaded` when the user presses the button.

There are two kinds:

| | `program` | `library` |
|---|---|---|
| What it is | a program of its own | a `.so`, `.dll` or `.dylib` that is loaded into the viewer |
| Gets the picture | in memory that both see (one copy) | as the address of the pixels (no copy) |
| If it crashes | only the action fails | the viewer closes, too |
| Languages | any | any with a C interface |

Both examples in the folder [plugins](../plugins) (`example-program`, `example-library`) do the same, one of each kind. They are a single source file each. The first one comes with the program: **Settings → Plugins → Example plugin**, off until you switch it on.

## plugin.toml

```toml
api = 2                     # of a program; a library has api = 1
type = "program"            # or "library"
name = "Image upscaler"
version = "0.1.0"
file = "image-upscaler"     # .exe, .so, .dll or .dylib is added per system
keep_running = true         # a program only: stays for the next action, at most five minutes without work

[[action]]
id = "upscale-4x"
label = "Enlarge 4x"        # the text in the menu
input = "image"             # or "selection" (the selected part, else the whole picture), "path" (only the file name), or "marked"
output = "image"            # or "text", "none"; "data": something for the viewer itself, the action is not in the menu
```

The viewer adds the ending of the system to `file`, so the same `plugin.toml` works everywhere, but the program or library has to be built for
each system. Offer one archive per system and name the system in it as this project does: `NAME-linux-x86_64.zip`, `NAME-windows-x86_64.zip`,
`NAME-macos-arm64.zip`, `NAME-macos-x86_64.zip`. If the file for a system is missing, **Settings → Plugins** says so and does not start it.

With `input = "marked"` the viewer first opens a panel where the user paints over something. The plugin then gets 4 channels, and the fourth is 0 where the user has
painted and 255 everywhere else; the result has the same size, its fourth channel is not used.

A picture as the result becomes one step that can be undone. With `input = "selection"` a result of the same size goes back to its place in the
picture. If another picture is open by then, the result opens in a new window. A text is shown in a window of its own.

## Pixels

One byte per colour, 3 (red, green, blue) or 4 (and alpha) per pixel, the first row on top. A result may have 3 or 4 as well. Pictures with
16 bits or grey ones are converted before.

## A library

The two functions and the structures are in [exoimageviewer_plugin.h](exoimageviewer_plugin.h). The viewer calls them on a thread of its own, one
action at a time.

## A program

It reads messages from its standard input and writes messages to its standard output. A message is one line with one JSON object, its kind in
the field `type`:

```json
{"type":"progress","value":0.5}
```

- Always UTF-8, on Windows, too (Python: `sys.stdin.reconfigure(encoding="utf-8")`, the same for `stdout`). No new line inside of a message.
- Send each line at once (flush).
- Both sides leave out a kind and a field that they do not know: a later version may say more.
- A line that is no JSON object disturbs nothing, the viewer writes it to its own error output. For your notes there is the standard error output.
- Whole numbers above 2^53 go as text, because some languages round them.

| From the viewer | |
|---|---|
| `run` | do this: `action` (its `id`), `path` (the file, empty for a picture that is not saved yet), `memory`, `width`, `height`, `channels` (the picture; not with `input = "path"`), `settings` (texts by name, only for a plugin with models) |
| `memory` | the answer to `image`: write the result into the memory `name` |
| `cancel` | the result is not wanted any more; after five seconds the program is ended |

| From the program | |
|---|---|
| `progress` | `value` from 0 to 1 |
| `image` | asks for memory for the result: `width`, `height`, `channels` |
| `text` | `text`: a result for the user to read |
| `data` | `data`: a result for the viewer itself, any JSON |
| `done` | everything is written |
| `failed` | `reason`, shown to the user; with `gigabytes` (a number): so much memory would have to be free |
| `cancelled` | after `cancel` |

A whole talk, the lines of the program with `<`:

```
> {"type":"run","action":"negative","memory":"/proc/1234/fd/17","width":800,"height":600,"channels":3,"path":"/home/me/a.jpg"}
< {"type":"progress","value":0.5}
< {"type":"image","width":800,"height":600,"channels":3}
> {"type":"memory","name":"/proc/1234/fd/18"}
< {"type":"done"}
```

When the input ends, the viewer does not need the program any more: it ends by itself.

On Linux the name of a file can be bytes that are no UTF-8. Then `path` is only good for showing, and beside it stands `path_bytes`, the bytes as a list of numbers:
`"path":"/a/\ufffd.jpg","path_bytes":[47,97,47,233,46,106,112,103]`.

A program in Python that gives the size of the picture as a text (Linux and macOS: with `#!/usr/bin/env python3` in the first line it can be the `file` itself):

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

The rows of a picture follow each other without a gap (`width * channels` bytes). How to open the memory:

- **Linux:** the name is a path like `/proc/1234/fd/17`: open it as a file, then map or read it.
- **Windows:** the name of a file mapping: `OpenFileMapping` and `MapViewOfFile` (in Python `mmap.mmap(-1, length, tagname=name)`).
- **macOS:** the name for `shm_open`, then `mmap`.

## Texts in other languages

`name` and `label` are English. For German and Hungarian there can be `names = { de = "…", hu = "…" }` beside `name` (also of a model), and `labels` beside `label`.

## Models

Files that are too large to come with a plugin are named in `plugin.toml`. The viewer lists them in **Settings → Plugins**, loads them down when the user presses the
button, compares the checksum and removes them on request. The actions of such a plugin are in the menu **Image → AI**, each one only if all models it `needs` are there.

```toml
[[action]]
id = "upscale-2"
label = "Enlarge 2×"
needs = ["upscale"]         # ids of models

[[model]]
id = "upscale"
name = "Enlarge"
license = "BSD-3-Clause"
page = "https://example.org"    # to read about it
engine = false              # true: what runs the models; it is loaded with the first of them, and every action needs it

[[model.file]]
name = "upscale.onnx"       # its place in the folder of this plugin's models
address = "https://example.org/v1/upscale.onnx"
size = 4866396              # bytes of the finished file, and its SHA-256
sha256 = "924ebad6532777303582d4ce7811849b88869231a3ae7093e0f21200249df8d5"
system = "linux-x86_64"     # only if the file is for one system: "windows-x86_64", "macos-aarch64" …
part = { at = 2654, size = 7205021 }    # only if it is one file inside a .zip: where its compressed bytes lie
```

A program with models gets these `settings` with every `run`:

| | |
|---|---|
| `models` | the folder with the files |
| `device` | `graphics` or `processor`: what the user wants |

and may say `{"type":"used","device":"graphics","reason":""}` (or `processor`) before `done`: the status bar then tells the user (`reason`: why it was not the graphics card, may be
empty).

## A player

A program can also show files the viewer does not know. It has a part `[player]` instead of (or besides) an `[[action]]`. The only one so far is
[plugins/video-player](../plugins/video-player), and the names of the properties below are those of mpv. This part may still change with a new
version of the viewer.

```toml
[player]
types = ["mp4", "mkv"]      # endings of file names

[player.library]            # only if it needs one of the system: the viewer looks for it and says in Settings → Status if it is missing
name = "mpv"
linux = "libmpv.so.2"
windows = "libmpv-2.dll"
macos = "libmpv.2.dylib"
```

The viewer starts the program with the place of the library (empty if it needs none):

| Start | |
|---|---|
| `play` library | stays and talks as described below |
| `still` library side file | says `{"type":"picture","width":320,"height":180}`, writes the pixels after this line (4 bytes each, not larger than `side`) and ends |
| `version` library | says `{"type":"version","text":"…"}` and ends |

Messages as above:

| From the viewer | |
|---|---|
| `open` | another file: `path` (and `path_bytes`, see above) |
| `close` | no file any more |
| `picture` | draw into this `memory` from now on: two pictures of `width` × `height`, one after the other, 4 bytes per pixel; `number` is the name of this memory in what follows |
| `taken` | the picture at the `place` (0 or 1) of the memory with this `number` has been shown, it can be used again |
| `grab` | write the picture that is seen now into this `memory`, in this `width` and `height` |
| `set` | `property`, `value` (a text): `pause`, `volume`, `mute`, `aid`, `sid` … |
| `do` | `command`, a list of texts: `["seek","10","relative+exact"]`, `["frame-step"]` … |

| From the program | |
|---|---|
| `opened` | `path` |
| `failed` | `path`, `reason` |
| `shown` | the first picture, or the one after a `seek`, is there |
| `is` | `property`, `value` (a text): `time-pos`, `duration`, `pause`, `eof-reached`, `dwidth`, `dheight`, `track-list` … |
| `ready` | the memory with this `number` is open |
| `frame` | a picture is drawn: `number`, `place` |
| `grabbed` | `done`: true or false |
| `error` | `reason`: it cannot go on |

## A document

A program can show files page by page. It has a part `[document]`:

```toml
[document]
types = ["pdf", "djvu"]     # endings of file names; the viewer has to know the type (crates/exoimage-core/src/filetypes.rs)
```

The library [plugins/document-host](../plugins/document-host) does the whole talk below: a plugin in Rust only gives it a function that opens a file and
answers with the sizes of the pages, pieces of a page as pixels, and the text of a page. [plugins/pdf-djvu](../plugins/pdf-djvu) and
[plugins/text-documents](../plugins/text-documents) are made with it.

The viewer starts the program once, without arguments, and opens all files in it. Messages as above. `id` is a number that the viewer gives to an open file:

| From the viewer | |
|---|---|
| `open` | `id`, `path` (and `path_bytes`, see above), `password` (empty at first) |
| `draw` | `id`, `memory`, `length` (of the memory), `page`, `page_width`, `page_height`, `x`, `y`, `width`, `height`: the page is that large in pixels; draw the piece that starts at `x`, `y` into this memory, 4 bytes per pixel, on white |
| `text` | `id`, `page` |
| `close` | `id` |

| From the program | |
|---|---|
| `opened` | `id`, `title`, `author`, `pages`: width and height of every page in points, `[[595,842],[595,842]]` |
| `refused` | `id`, `reason` (`password`, `encryption`, `too-large`, `damaged`, or `io` with the message in `detail`) |
| `drawn` | `id`, `done`: true or false |
| `text` | `id`, `text`; `null`: the page has no text of its own |

Pages count from 0. The files are independent of each other: a long one must not keep another one waiting. The program ends by itself when it has had nothing to do for
some minutes; the viewer starts it again.

## Pictures of other formats

A program can read files the viewer does not know, and give the picture. It has a part `[pictures]`:

```toml
[pictures]
types = ["psd", "kra", "xcf"]   # endings of file names
```

The only one so far is [plugins/layered-pictures](../plugins/layered-pictures), and the viewer asks it for exactly these files: Photoshop, Krita, OpenRaster and
GIMP. Everywhere a picture is loaded (the window, the thumbnails, batch processing) it comes from there; without the plugin such files are left out of a folder.

The talk is that of an action: `run` with `action = "picture"` and the `path`, no picture in it. The program answers with `image`, writes the pixels into the
memory it gets, and says `done`; or `failed` with a `reason`. Two more messages are possible:

| From the program | |
|---|---|
| `deep-image` | instead of `image`: 16 bits per colour, two bytes each, the lower one first |
| `profile` | `data`: the colour profile (ICC) of these pixels as Base64, before `done` |

If the file was encrypted, it is only in the memory and must not come to a disk: then `path` is empty, and in the `settings` stand `content` (the name of a memory
with the file) and `length` (its bytes).
