# Writing a plugin

A plugin adds entries to **Tools → Plugins**. It is a folder with a file `plugin.toml` and a program or a library. The viewer looks for such
folders in `plugins` beside its settings file (**Settings → Plugins → Open folder**) and in `plugins` beside the program. Every plugin is off until
the user switches it on; only those of this project are on from the start: the video player, the AI image tools, the AI assistant, PDF and DjVu, and the text documents,
whose program is loaded into `plugins/text-documents/downloaded` when the user presses the button.

There are two kinds:

| | `program` | `library` |
|---|---|---|
| What it is | a program of its own | a `.so`, `.dll` or `.dylib` that is loaded into the viewer |
| Gets the picture | in memory that both see (one copy) | as the address of the pixels (no copy) |
| If it crashes | only the action fails | the viewer closes, too |
| Languages | any | any with a C interface |

Both examples in the folder [plugins](../plugins) (`example-program`, `example-library`) do the same, one of each kind. They are a single source file each and need only `rustc`.

## plugin.toml

```toml
api = 1
type = "program"            # or "library"
name = "Image upscaler"
version = "0.1.0"
file = "image-upscaler"     # .exe, .so, .dll or .dylib is added per system
keep_running = true         # a program only: stays for the next action, at most five minutes without work

[[action]]
id = "upscale-4x"
label = "Enlarge 4x"        # the text in the menu
input = "image"             # or "selection" (the selected part, else the whole picture), "path" (only the file name), or "marked"
output = "image"            # or "text", "none"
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

It reads messages from its standard input and writes messages to its standard output. A message is one line of UTF-8, its fields with a tab between
them. Inside a field a tab is `\t`, a new line `\n` and a backslash `\\`. Write the output at once (flush). The standard error output is free.

| From the viewer | |
|---|---|
| `run` action memory width height channels path | do this; `memory` is empty with `input = "path"` |
| `memory` name | the answer to `image`: write the result there |
| `cancel` | stop; after two seconds the program is ended |

| From the program | |
|---|---|
| `progress` 0.5 | from 0 to 1 |
| `image` width height channels | asks for memory for the result |
| `text` text | a result that is a text |
| `done` | everything is written |
| `failed` reason | shown to the user; `failed` `memory` 4.5: so many GB would have to be free |
| `cancelled` | after `cancel` |

When the input ends, the viewer does not need the program any more.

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

A program with models gets lines before every `run`, a tab between the fields:

| From the viewer | |
|---|---|
| `set` `models` folder | where the files are |
| `set` `device` `graphics` or `processor` | what the user wants |

and may say `used` `graphics` or `processor` reason before `done`: the status bar then tells the user (the reason, why it was not the graphics card, may be empty).
A program ignores a line it does not know, and so does the viewer.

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
| `still` library side file | says `picture` width height, writes the pixels (4 bytes each, not larger than `side`) to its output and ends |
| `version` library | says `version` text and ends |

Lines as above, with tabs between the fields:

| From the viewer | |
|---|---|
| `open` file, `close` | another file, none |
| `picture` memory number width height | draw into this memory from now on: three pictures of this size, one after the other, 4 bytes per pixel |
| `taken` number place | the picture at this place (0 to 2) has been shown, it can be used again |
| `grab` memory width height | write the picture that is seen now in this size |
| `set` property value | `pause`, `volume`, `mute`, `aid`, `sid` … |
| `do` command … | `seek 10 relative+exact`, `frame-step` … |

| From the program | |
|---|---|
| `opened` file, `failed` file reason | |
| `shown` | the first picture, or the one after a `seek`, is there |
| `is` property value | `time-pos`, `duration`, `pause`, `eof-reached`, `dwidth`, `dheight`, `track-list` … |
| `ready` number | the memory of `picture` is open |
| `frame` number place | a picture is drawn |
| `grabbed` 1 or 0 | |
| `error` reason | it cannot go on |

## A document

A program can show files page by page. It has a part `[document]`:

```toml
[document]
types = ["pdf", "djvu"]     # endings of file names; the viewer has to know the type (src/filetypes.rs)
```

The library [plugins/document-host](../plugins/document-host) does the whole talk below: a plugin in Rust only gives it a function that opens a file and
answers with the sizes of the pages, pieces of a page as pixels, and the text of a page. [plugins/pdf-djvu](../plugins/pdf-djvu) and
[plugins/text-documents](../plugins/text-documents) are made with it.

The viewer starts the program once, without arguments, and opens all files in it. Lines as above, with tabs between the fields. `id` is a number that the viewer gives to an open file:

| From the viewer | |
|---|---|
| `open` id file password | the password is empty at first |
| `draw` id memory length page page-w page-h x y w h | the page is page-w × page-h pixels large: draw the piece w × h that starts at x, y into this memory, 4 bytes per pixel, on white |
| `text` id page | |
| `close` id | |

| From the program | |
|---|---|
| `opened` id title author sizes | the sizes of all pages in points: `595 842;595 842` |
| `refused` id reason detail | `password`, `encryption`, `too-large`, `damaged`, or `io` with the message |
| `drawn` id 1 or 0 | |
| `text` id 1 text, or `text` id 0 | 0: the page has no text of its own |

Pages count from 0. The files are independent of each other: a long one must not keep another one waiting. The program ends by itself when it has had nothing to do for
some minutes; the viewer starts it again.
