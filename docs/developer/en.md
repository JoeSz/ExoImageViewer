# ExoImageViewer: for developers

Languages: English · [Magyar](hu.md) · [Deutsch](de.md)

How the program is built, how to run and test it, and how to add something: a plugin, a skin, a language, or a change of the program itself.
What the program does for its users is in the [user guide](../guide/en.md).

| I want to … | Read |
|---|---|
| … add a function without touching the program | [A first plugin](#a-first-plugin), then [Writing a plugin](../plugins.md) |
| … change colours and icons | [Making a skin](../skins.md) (no programming) |
| … translate it into my language | [Texts and languages](#texts-and-languages) |
| … build it, or change the program itself | [Building](#building) and everything after it |
| … report a fault | [Faults and proposals](#faults-and-proposals) |

## The parts

The program is written in Rust, its windows in [Slint](https://slint.dev). There is no browser in it and no garbage collector; the buttons and lists are drawn by Qt on Linux and by Slint itself on Windows and macOS.

```mermaid
flowchart LR
    ui["ui/*.slint<br>the windows"] <--> app["src/app.rs, src/app/<br>connects windows and work"]
    app --> work["src/<br>the work, without windows"]
    work --> core["crates/exoimage-core<br>picture files, data, plugin host"]
    work <-->|JSON lines and<br>shared memory| plugins["plugins/<br>programs of their own"]
    browser["ExoImageBrowser"] --> core
```

| Folder | What is in it |
|---|---|
| `ui/` | the windows; `main.slint` is the main one, `tr.slint` has the texts that are used from Rust |
| `src/app.rs`, `src/app/` | what happens when something is clicked: one file for each window or panel |
| `src/` | the work itself, one file for each subject: `prefetch.rs` loading ahead, `edit/` changing a picture, `batch/` many pictures, `screenshot/`, `print.rs`, `settings.rs` … The first lines of every file say what it is for. |
| `crates/exoimage-core/` | shared with [ExoImageBrowser](https://github.com/JoeSz/ExoImageBrowser): reading and writing picture files (`image_io/`), file types, small pictures, finding and running plugins (`plugins/`), setting up Ollama (`setup/`) |
| `crates/layered/` | reads the files of Photoshop, Krita, OpenRaster and GIMP; for the last one it lays the layers over each other (`blend.rs`) |
| `plugins/` | the plugins that come with the program, and two examples |
| `../exocommon/` | beside the project: the settings window and the skins of all Exo programs ([exocommon](https://github.com/JoeSz/exocommon)) |
| `lang/` | the translations |
| `docs/` | the user guide (it is built into the program), these pages, how to write plugins and skins |
| `tools/` | the scripts that make the packages |

`src/main.rs` and `src/starter.rs` are only the small file that is clicked. On Linux it loads the program itself (`exoimageviewer.app`, a library) when it runs, so that it can still say something when Qt is missing.

### How a picture gets onto the screen

1. `src/folder.rs` knows the pictures of the folder and their order.
2. `src/prefetch.rs` has a few threads that read the picture and its neighbours. They stay in the memory up to the limit from the settings, so the next picture is there at once.
3. `crates/exoimage-core/src/image_io/load.rs` recognises the file by its first bytes, not by its name, and unpacks it. Other formats have files of their own beside it (`heic.rs`, `jxl.rs`, `layers.rs`, `svg.rs`). Colour profiles are not applied to the pixels, they are kept beside them (`LoadedImage::colours`) and used when something is drawn (`colour.rs`, `src/app/colours.rs`).
4. `src/view/` draws the part that is seen in the size that is needed. Smaller copies are made beforehand, so zooming stays quick.

**Nothing slow runs on the thread of the window.** Work goes to a thread of its own, and its result comes back with `slint::invoke_from_event_loop`; `in_thread` in `src/app.rs` does both.

### How a picture is saved

A new file is first written beside the old one and only then takes its place, in one step (`write_atomic` in `image_io/save.rs`). If something goes wrong, the old file is still there. Changes are kept as a list of steps (`src/edit/`), so every one of them can be undone, and JPEG files that are only turned or cropped are changed without unpacking them.

## Building

You need a current stable Rust ([rustup](https://rustup.rs)). On Linux also Qt 6 with its headers, a C++ compiler, clang, cmake and libjpeg-turbo.

Arch Linux:

```bash
sudo pacman -S --needed rustup base-devel clang cmake pkgconf qt6-base qt6-svg qt6-wayland libjpeg-turbo
rustup default stable
git clone https://github.com/JoeSz/exocommon.git
git clone https://github.com/JoeSz/ExoImageViewer.git
cd ExoImageViewer
QMAKE=/usr/bin/qmake6 cargo build
target/debug/exoimageviewer picture.jpg
```

`exocommon` is the settings window that all Exo programs share; it has to lie beside the folder of the project.

(`cargo run` alone does not put the library of the program beside the starter on Linux.)

Debian 13, Windows and macOS: every step is in [.github/workflows/build.yml](../../.github/workflows/build.yml), with all packages by name. If the system has no libjpeg-turbo 3, build with `TURBOJPEG_SOURCE=vendor` and `--features bundled-jpeg`. The program for Windows is also built on Linux, with `--target x86_64-pc-windows-gnu`.

The plugins are built together with the program. While you work on them they lie as single programs in `target/debug`; the program looks for each in `plugins/NAME` beside itself, together with its `plugin.toml`. The easiest way to get all of it into place:

```bash
QMAKE=/usr/bin/qmake6 cargo build --release
tools/pack-linux.sh          # dist/linux/exoimageviewer/ : the program with its plugins and skins, ready to run, and the .tar.gz
```

## Testing

```bash
cargo build --workspace --bins                              # the tests start the plugins
cargo test --workspace                                      # all tests
cargo test --lib sealed                                     # only those with this word in their name
cargo clippy --workspace --all-targets -- -D warnings       # must say nothing
cargo fmt
```

- The tests stand at the end of the file they belong to. Pictures for them are drawn while they run (`crates/exoimage-core/src/test_fixtures.rs`), so there are no picture files in the project, and nothing is left behind.
- No test needs the internet or a real model. Servers are imitated.
- Tests marked `ignored` need something that is not everywhere, for example a desktop; the reason stands beside them.

Useful while trying things out:

| Variable | What it does |
|---|---|
| `EXOIMAGEVIEWER_TIMING=1` | writes how long everything takes to the terminal |
| `EXOIMAGEVIEWER_SETTINGS=FILE` | other settings than your own; plugins and skins are then looked for beside this file, too |
| `EXOIMAGEVIEWER_MPV=FILE` | this libmpv for the tests of the video player |
| `EXOIMAGEVIEWER_MODELS=FOLDER` | with it the tests also run the real AI models of `image-ai`, if they are there |

## A first plugin

A plugin can be written in any language. This one is in Python, for Linux and macOS, and shows the size of the picture as a text.

1. **Settings → Plugins → Open folder.** Make a folder `picture-size` there.
2. Put a file `plugin.toml` into it:

   ```toml
   api = 2
   type = "program"
   name = "Picture size"
   version = "1.0.0"
   file = "picture-size"

   [[action]]
   id = "size"
   label = "Size of the picture"
   output = "text"
   ```

3. And beside it the program `picture-size`:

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

4. **Check again**, switch it on, and choose **Tools → Plugins → Size of the picture**.

![The new plugin has answered](pictures/plugin-en.webp)

A plugin can also change the picture, get only the selected part or what the user has painted over, load models, or open whole new kinds of files. All of that, with every message and an example for each kind, is in **[Writing a plugin](../plugins.md)**. The folders [plugins/example-program](../../plugins/example-program) and [plugins/example-library](../../plugins/example-library) can be taken as a beginning.

![The page of the plugins](../guide/pictures/plugins-en.webp)

The plugins of the program itself work in the same way:

| Plugin | What it does | Good to learn from |
|---|---|---|
| `image-ai` | enlarging, removing, reading text | models, progress, graphics card or processor |
| `ai-assistant` | descriptions with a language model | pieces of a text while it is written |
| `ai-image-edit` | draws into a painted part | talking with a server |
| `cloud-services` | models in the internet | the only part that may go there |
| `secret-files` | encrypting and hiding | results only for the program (`data`) |
| `video-player` | videos | a program that keeps running and draws |
| `pdf-djvu`, `text-documents` | documents | files page by page, with `document-host` |
| `layered-pictures` | pictures | files of Photoshop, Krita, OpenRaster and GIMP, with `crates/layered` |

## Skins

A skin is a folder or a zip file with colours and, if you like, icons. There is no program in it, so nobody needs to be able to code. **[Making a skin](../skins.md)** has every colour and the name of every icon. The same skin works in ExoImageBrowser and ExoMotion.

![The page of the skins](pictures/appearance-en.webp)

## Texts and languages

The text in the program is English: `@tr("Rotate left")` in the `.slint` files, and the functions in `ui/tr.slint` for texts that come from Rust. The translations are in `lang/LANGUAGE/LC_MESSAGES/exoimageviewer.po` and are built into the program. [Poedit](https://poedit.net) or any text editor opens them.

**Correcting a text:** change the line `msgstr` below the English one.

**A new language**, for example French:

1. Copy `lang/de` to `lang/fr` and translate the `msgstr` lines. What is missing stays English.
2. Add the language to the list in `ui/settings_window.slint`, and its code in `src/app.rs` where `"hu"` and `"de"` stand (there are three places).
3. The user guide: copy `docs/guide/en.md` to `fr.md`, translate it and add it to `LANGUAGES` in `src/guide.rs`. This can come later.
4. The plugins say their names themselves: `names` and `labels` in each `plugin.toml`.

Short words are best: a button in German or Hungarian is easily twice as long as in English, so look at the windows once in your language.

## Changing the program

- **One subject, one file.** The work does not know the windows (`src/`), the windows do not do the work (`src/app/`, `ui/`). So most things can be tested without a window.
- **A new function of the main window** usually has four parts: the entry in `ui/main.slint`, a callback, the function in `src/app/`, and the translations.
- **Comments say why**, in English and in plain words. The code says what.
- **No new dependency without need.** Every line in `Cargo.toml` says what it is for.
- **Pictures of people stay with them.** Nothing goes into the internet unless the user has pressed a button for it, and what is encrypted never comes to the disk unencrypted. Changes that would alter this are not taken.
- After a change of the user guide: `target/debug/exoimageviewer --write-guide docs/guide` makes its web pages anew.

## Releases

The version stands in `Cargo.toml`. A tag with the same number (`v0.46.0`) starts the build on GitHub: tests, then the packages for Linux, Windows and macOS, and at the end the release with their checksums. The names of the files must stay as they are, because **Look for a newer version** in the program looks for them.

## Faults and proposals

Please write to the [issues](https://github.com/JoeSz/ExoImageViewer/issues): what you did, what you expected, and what happened instead. **Help → About** says the version, and **Settings → Status** has a button that copies what the program found on your system. If one certain file makes trouble, it helps most to have it; look first whether there is something private in it (**Tools → Bytes of the file** shows what is inside).

For a larger change, please ask there first, before you put work into it. The licence is GPL-3.0-or-later; what you contribute comes under the same one.
