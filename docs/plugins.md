# Writing a plugin

A plugin adds entries to **Tools → Plugins**. It is a folder with a file `plugin.toml` and a program or a library. The viewer looks for such
folders in `plugins` beside its settings file (**Settings → Plugins → Open folder**) and in `plugins` beside the program. Every plugin is off until
the user switches it on.

There are two kinds:

| | `program` | `library` |
|---|---|---|
| What it is | a program of its own | a `.so`, `.dll` or `.dylib` that is loaded into the viewer |
| Gets the picture | in memory that both see (one copy) | as the address of the pixels (no copy) |
| If it crashes | only the action fails | the viewer closes, too |
| Languages | any | any with a C interface |

Both examples in the folder [plugins](../plugins) do the same, one of each kind. They are a single source file each and need only `rustc`.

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
input = "image"             # or "selection" (the selected part, else the whole picture), or "path" (only the file name)
output = "image"            # or "text", "none"
```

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
| `failed` reason | shown to the user |
| `cancelled` | after `cancel` |

When the input ends, the viewer does not need the program any more.

The rows of a picture follow each other without a gap (`width * channels` bytes). How to open the memory:

- **Linux:** the name is a path like `/proc/1234/fd/17`: open it as a file, then map or read it.
- **Windows:** the name of a file mapping: `OpenFileMapping` and `MapViewOfFile` (in Python `mmap.mmap(-1, length, tagname=name)`).
- **macOS:** the name for `shm_open`, then `mmap`.
