# The source code of ExoImageViewer

Languages: English · [Magyar](code.hu.md) · [Deutsch](code.de.md)

For somebody who sees this code for the first time: what is where, what happens from the start of the program to the picture on the screen, who owns what, and where to begin with a change. How to build it: [Building](building.en.md). The short overview and everything about plugins, skins and translations: [For developers](en.md).

- [The map](#the-map)
- [From the start to the picture](#from-the-start-to-the-picture)
- [Who owns what](#who-owns-what)
- [The threads](#the-threads)
- [How a change of the picture works](#how-a-change-of-the-picture-works)
- [How a plugin is run](#how-a-plugin-is-run)
- [Where to begin](#where-to-begin)
- [All files](#all-files)

Every source file begins with a few lines that say what it is for. If this page and a file disagree, the file is right. (Words like "round 3, task 30" in those lines are numbers of an old work list; they mean nothing else.)

## The map

There are four layers. Each knows only those below it.

| Layer | Where | What it does |
|---|---|---|
| Windows | `ui/*.slint` | what is seen: menus, buttons, fields. No decisions. |
| Connection | `src/app.rs`, `src/app/` | what happens on a click or a key; fills the windows |
| Work | `src/` | everything that can be done without a window, and so tested without one |
| Files | `crates/exoimage-core/` | reading and writing picture files, running plugins; shared with ExoImageBrowser |

Beside them stand the plugins (`plugins/`), which are programs of their own, and the folder `../exocommon`, which has the settings window, the menus, the skins and the places for settings and data of all Exo programs.

Four files are worth reading first, in this order:

1. `src/lib.rs`: the command line, and what the program does with it
2. `src/app.rs`, the beginning up to `run`: the state of the program and the start of the window
3. `src/prefetch.rs`: loading pictures ahead
4. `src/view/render.rs`: drawing them

## From the start to the picture

**1. The file that is clicked.** `src/main.rs` is tiny. On Windows and macOS it calls `exoimageviewer_app::main()` at once. On Linux it is the *starter* (`src/starter.rs`): it loads the real program, a library beside it, while it runs, and calls its function `exoimageviewer_main`. If Qt is missing, that fails, and the starter can still open a small window that says which packages are needed.

**2. The command line.** `main()` in `src/lib.rs` reads it. Work without a window (`--batch`, `--no-gui`, `--series` ...) is done right there, and the program ends. Otherwise:

- `Settings::load()` reads the settings.
- `single_instance::claim` looks whether the program already runs and only one is wanted. Then that one gets the file name, and this one ends.
- `storage::begin()` finds the folders for settings and data, and moves older ones there.
- `app::run(...)` opens the window and returns when it is closed.

**3. The window.** `run` in `src/app.rs` makes the `MainWindow`, puts the `AppState` in its place, starts the loading threads, ties every button to its function (`connect_callbacks`), and opens the file with `open_path`. Then the event loop runs until the program ends; at the end the settings are saved.

**4. The folder.** `open_path` makes a `FolderList` (`src/folder.rs`): all pictures of the folder in their order, and the place of the current one.

**5. Asking for the picture.** `show_path` is the heart of it, and every way to another picture ends there. Documents go to `src/app/pdf.rs` and videos to `src/app/video.rs`. For a picture it tells the `Prefetcher` what is wanted now: this picture first, then two on each side. If the picture is already in the memory, it is shown at once. If not, the old one stays on the screen until the new one is ready.

**6. Loading.** A thread of the `Prefetcher` calls `load_image` (`crates/exoimage-core/src/image_io/load.rs`). It looks at the first bytes of the file to see what it is, unpacks it, and turns it the way the camera noted. From the result, `MipChain::build` makes smaller copies, each half as large as the one before. Both together are a `Prepared`.

**7. Back in the window.** The thread calls `handle_prefetch_events` through the event loop. If the user still waits for this picture, `display` takes it: new `ViewState`, no edits, no selection, the window takes the right size, `redraw`.

**8. Drawing.** `redraw` makes a buffer of exactly as many pixels as the canvas has. `render_view` (`src/view/render.rs`) takes the part that can be seen from the copy that fits best, and brings it to the right size. On the way the colours go from the profile of the picture to that of the monitor (`src/app/colours.rs`). What is open lays itself over it: effects, the drawing, the corners of a page. The finished buffer goes to Slint as an image (`set_canvas_image`), and Slint only shows it.

`EXOIMAGEVIEWER_TIMING=1` writes the time of most of these steps to the terminal.

## Who owns what

| Type | File | What it is |
|---|---|---|
| `AppState` | `src/app.rs` | everything the main window knows. There is exactly one, on the thread of the window; `with_state(\|st\| ...)` lends it out. |
| `Settings` | `src/settings.rs` | what is in the settings file. `AppState` owns it. It is written at the end of the program; a few windows write it at once. |
| `FolderList` | `src/folder.rs` | the files of the folder, their order, and the current one |
| `Prefetcher` | `src/prefetch.rs` | the loading threads and the pictures in the memory. Decides what is thrown away when the memory for it is full. |
| `LoadedImage` | `image_io/load.rs` | one picture as it came out of its file: pixels, format, orientation, colour profile |
| `MipChain` | `src/view/render.rs` | the smaller copies of it for drawing |
| `Prepared` | `src/prefetch.rs` | both of them. Held through `Arc`, so the cache and the screen share one. |
| `ViewState` | `src/view/state.rs` | zoom and place: turns points of the screen into points of the picture and back |
| `Selection`, `Shape` | `src/view/` | the selected part, in pixels of the picture |
| `EditState` | `src/app.rs` | only there when the picture was changed: a `History` and the `MipChain` of the changed picture |
| `History`, `EditOp` | `src/edit/` | the list of changes. The original always stays. |
| `UnsavedGuard` | `src/edit/mod.rs` | remembers what the user wanted while the question about unsaved changes is open |
| `Plugin`, `Job`, `Answer` | `exoimage-core/src/plugins/` | a plugin that was found, one order to it, and what came back |
| `Platform` | `src/platform.rs` | what differs between the systems: trash, screenshots, starting other programs |

Three rules go with it:

- **Never call `with_state` inside `with_state`.** The state is in a `RefCell`, and the program would end with an error. Functions that need the state while somebody already has it get it as `st: &mut AppState`.
- **Only the thread of the window touches the window and the state.** Other threads send their result there.
- **Places are in pixels of the picture**, not of the screen, wherever something has to last (selection, drawing, edits). They are only turned into places on the screen for drawing.

Most panels keep what is theirs in a field of `AppState` with the name of their file: `draw`, `straighten`, `clear`, `tone`, `compare`, `pdf`, `video`. `None` means the panel is closed. Other windows (many pictures, animation, bytes, encrypting) keep their state in their own file.

## The threads

The thread of the window must never wait. Everything that can take longer than a moment runs beside it.

| Who | File | For what |
|---|---|---|
| loading, 2 threads | `src/prefetch.rs` | one for the picture the user waits for, the other for the neighbours |
| `work` | `in_thread` in `src/app.rs` | one thing after which something in the window changes. This is the usual way. |
| `save` | `src/app.rs` | saving; the program waits for it before it ends |
| small pictures | `src/thumbs.rs` | only those the strip shows, and a few beside them |
| `batch-1`, `-2` ... | `src/batch/run.rs` | many pictures |
| `pdf` | `src/pdf/worker.rs` | pages of documents; what was asked for last comes first |
| the frames of an animation | `src/app/player.rs` | a few frames ahead |
| drawings | `src/app/vector.rs` | SVG sharp at the current zoom |
| `file-watch` | `src/app/editors.rs` | sees when another program changes the file |
| `single-instance` | `src/single_instance.rs` | waits for file names from later starts |
| `shortcut` | `src/hotkey.rs` | waits for keys while another program is in front |
| one for each running plugin | `exoimage-core/src/plugins/mod.rs` | reads what the plugin says |

Results come back with `slint::invoke_from_event_loop`. `in_thread(ui, work, then)` does all of it: `work` runs beside the window, `then` gets the window and the result.

```rust
in_thread(
    ui,
    move || read_something_slow(&path),             // another thread: no window, no state here
    |ui, result| ui.set_info_text(result.into()),   // the thread of the window again
);
```

By the time `then` runs, the user may have gone on to another picture. So compare first whether the result still belongs to what is on the screen.

Loops over all pixels are split between the processor cores by rows (`par_rows` in `crates/exoimage-core/src/pixels.rs`).

## How a change of the picture works

Rotating left, as an example:

1. The menu entry, the button and the key in `ui/main.slint` all call the callback `edit-op` with the name `"rotate-left"`.
2. `connect_callbacks` in `src/app.rs` makes `EditOp::Rotate270` out of the name and hands it to `edit(ui, |history| history.push(...))`.
3. `edit` makes an `EditState` if there is none yet, adds the step, makes the smaller copies anew and draws.
4. `apply` in `src/edit/ops.rs` does the work on the pixels: old picture in, new picture out.

**Undo** takes the last step off the list and plays the others again from the original. So there is no copy of the picture for each step.

**Saving** (`save` in `src/app.rs`) asks whether a JPEG was only turned, mirrored or cropped. Then `src/image_io/jpeg_lossless.rs` moves its blocks without unpacking them. Everything else goes through `image_io/save.rs`: pack in the memory, put back the camera data, write beside the file, and put it in the place of the old one in one step.

**Before something would be lost**, every way out goes through `guarded(ui, AfterAsk::...)`. If there are unsaved changes it asks first, and does what was wanted after the answer.

## How a plugin is run

1. At the start `exoimage-core/src/plugins/` looks for folders with a `plugin.toml`; `src/plugins.rs` says where.
2. `src/app/plugins.rs` makes menu entries out of their actions.
3. A click makes a `Job`: which action, the picture or a part of it, the values from the settings.
4. For a plugin that is a program, the picture is put into memory that both can see (`shared_memory.rs`). Orders and answers go as one line of JSON each through its input and output (`messages.rs`). A plugin that is a library is called directly.
5. The `Answer` is a picture, a text or nothing. A picture becomes one step of the history, like every other change.

If a plugin that is a program crashes, the viewer goes on. A plugin with `keep_running` stays for a while after its work, so a large model need not be loaded each time.

Documents, videos and pictures with layers use the same plugins, but have a talk of their own: `src/documents.rs`, `src/video.rs`, `src/layers.rs`.

## Where to begin

| I want to … | Begin here |
|---|---|
| … add a **change of the picture** | a new `EditOp` in `src/edit/ops.rs` and its work in `apply`; then entry and callback in `ui/main.slint` and the function in `src/app.rs`, like those for rotating |
| … add a **step for many pictures** | `StepKind` in `src/batch/steps.rs`, its fields in `ui/batch_steps.slint`, its name on the command line in `src/batch/cli.rs` |
| … read a **new kind of file** | inside the program: `FileFormat` and `load.rs` in `image_io/`, a file of its own beside `heic.rs`, and the endings in `filetypes.rs`. Without touching the program: a plugin with a `[pictures]` or `[document]` part ([Writing a plugin](../plugins.md)) |
| … add a **setting** | the field with its usual value in `src/settings.rs`, its line in `src/app/options.rs`, its text in `ui/settings_text.slint` |
| … add a **button to the toolbar** | its name in `ALL` in `src/toolbar.rs`, icon and text in `ui/toolbar.slint`, what it does in `ui/main.slint` |
| … add a **key** | `key-pressed` in `ui/main.slint`, and the list of keys in the user guide |
| … add a **panel under the canvas** | `src/app/redeye.rs` is the smallest one to copy; `src/app/panels.rs` has to know it, too |
| … change **how something is drawn** | `redraw` in `src/app.rs`, then `src/view/render.rs` |
| … change something for **one system only** | `src/platform.rs`, `src/screen.rs`, `src/screenshot/` |
| … change the **settings window, menus or skins** | these are in [exocommon](https://github.com/JoeSz/exocommon) and change in all Exo programs |

To find the code behind something you see: search for its English text in `ui/`. Beside it stands the name of a callback, for example `open-rename`. In Rust the same one is called `on_open_rename`.

## All files

### `src/`: the program

| File | What is in it |
|---|---|
| `main.rs` | the file that is started |
| `starter.rs`, `starter/window.rs` | Linux: loads the program and helps when something is missing; its window is drawn without any library of the desktop |
| `lib.rs` | the command line, the work without a window, the order of the start |
| `app.rs` | the state, the main window, opening, paging, zoom, mouse and keys, saving |
| `settings.rs`, `storage.rs` | the settings file; the folders for settings and data |
| `folder.rs`, `tree.rs`, `thumbs.rs` | the pictures of a folder; the folder tree; small pictures |
| `prefetch.rs`, `memory.rs` | loading ahead; how much memory is still free |
| `info.rs`, `map.rs`, `described.rs` | the data in the properties panel; the small map; what the script photo-describe knows about a picture |
| `fileops.rs`, `clipboard.rs`, `wallpaper.rs` | copying, moving, renaming; the clipboard; the wallpaper |
| `print.rs` | where the picture goes on the paper, a PDF of it, the print dialog of the system |
| `animation.rs` | making and changing animations |
| `pdf.rs`, `pdf/layout.rs`, `pdf/worker.rs` | documents: how they are asked, where the pages are, the thread that draws them |
| `documents.rs`, `video.rs`, `layers.rs` | the talk with the plugins for documents, videos and pictures with layers |
| `hex.rs`, `hex_edit.rs` | the bytes of a file, and changing them |
| `sealed.rs` | encrypted pictures: decrypted only into the memory |
| `plugins.rs`, `downloads.rs`, `models.rs`, `shared_models.rs` | where plugins lie; plugins and models that are loaded down; the common model folder |
| `assistant.rs`, `image_editor.rs`, `model_program.rs`, `comfy_setup.rs` | language models and models that draw: what was chosen, starting and setting up their programs |
| `platform.rs`, `screen.rs`, `portal.rs`, `theme.rs` | what differs between the systems: trash and programs, the free part of the screen, the dialogs of Linux, light and dark |
| `single_instance.rs`, `hotkey.rs`, `integrate.rs`, `packages.rs`, `update.rs` | only one running program; keys from everywhere; start menu; how a package is installed; newer versions |
| `toolbar.rs`, `own_buttons.rs`, `image_browser.rs` | the toolbar; buttons of the user; the program for browsing |
| `guide.rs`, `outline.rs` | the user guide as a web page; from a mask to its outline |

### `src/app/`: one file for each window or panel

| File | What it connects |
|---|---|
| `menu.rs`, `toolbar.rs`, `bars.rs`, `panels.rs`, `status.rs` | menus, toolbar, "only the picture", opening and closing panels, the page "Status" |
| `strip.rs`, `tree.rs`, `details.rs`, `notes.rs`, `described.rs` | the strip, the folder tree, and the cards of the properties panel |
| `colours.rs`, `place.rs`, `dialogs.rs`, `tray.rs`, `skins.rs` | colours of the monitor, size and place of windows, dialogs, the icon beside the clock, skins |
| `tone.rs`, `effects.rs`, `develop.rs`, `redeye.rs`, `clear.rs`, `straighten.rs`, `draw.rs` | the tools that change the picture |
| `lens.rs`, `compare.rs`, `player.rs`, `vector.rs`, `subject.rs` | magnifier, two pictures, animations, drawings, selecting the subject |
| `pdf.rs`, `video.rs`, `document_ai.rs` | documents, videos, questions about a document |
| `batch_window.rs`, `animation_window.rs`, `print_window.rs`, `hex_window.rs`, `secret.rs` | the windows for many pictures, animations, printing, bytes, encrypting and hiding |
| `sealed.rs`, `editors.rs` | the question for a password; other programs for the file |
| `series.rs`, `standby.rs` | screenshots in a row, and by a key |
| `plugins.rs`, `models.rs`, `assistant.rs`, `image_editor.rs`, `ollama.rs`, `cloud.rs` | plugins, their models, and everything with AI |
| `options.rs`, `about.rs` | the settings window; "About" |

### `src/edit/`, `src/view/`, `src/batch/`, `src/screenshot/`

| File | What is in it |
|---|---|
| `edit/ops.rs`, `edit/history.rs`, `edit/mod.rs` | the steps, their list, the question before changes are lost |
| `edit/tone.rs`, `adjust.rs`, `enhance.rs`, `filters.rs`, `effect.rs`, `redeye.rs` | brightness and colours, "Improve image", grey and sepia, blur and sharpen, red eyes |
| `edit/document.rs` | a photographed page made straight |
| `edit/board.rs`, `drawing.rs`, `bubble.rs`, `fill.rs`, `picture.rs`, `overlay.rs`, `marks.rs` | drawing: mouse, elements, speech bubble, filling, pictures laid on it, text, the brush |
| `view/state.rs`, `render.rs`, `selection.rs`, `shape.rs`, `differences.rs` | zoom and place, drawing, the selection, its form, where two pictures differ |
| `batch/run.rs`, `ops.rs`, `steps.rs`, `naming.rs`, `list.rs`, `place.rs`, `cli.rs` | the run, the work on one file, its steps, the new names, the list, never taking one file for two, the command line |
| `screenshot/mod.rs`, `series.rs` | which way is taken; numbered pictures in a row |
| `screenshot/kwin.rs`, `kscreen.rs`, `spectacle.rs`, `other.rs`, `windows.rs`, `macos.rs`, `area.rs`, `area_window.rs` | the ways of each system; choosing an area on Windows |
| `image_io/jpeg_lossless.rs` | turning and cropping JPEG files without loss |

### `crates/`: shared with other programs

| File | What is in it |
|---|---|
| `exoimage-core/src/image_io/load.rs`, `save.rs` | reading and writing a picture |
| `image_io/heic.rs`, `jxl.rs`, `svg.rs`, `layers.rs`, `anim.rs`, `anim_write.rs`, and `raw.rs` | the formats with a way of their own |
| `image_io/metadata.rs`, `details.rs`, `exif_fields.rs`, `exif_write.rs`, `meta_edit.rs`, `resolution.rs` | camera data: keeping, showing, changing, removing |
| `image_io/notes.rs`, `xmp.rs`, `iptc.rs` | title, description, tags and rating |
| `image_io/opened.rs` | whether a file is read from the disk or, when it was encrypted, from the memory |
| `colour.rs`, `filetypes.rs`, `fonts.rs`, `small.rs`, `pixels.rs`, `memory.rs` | colour profiles, file types, fonts, small pictures, helpers |
| `plugins/mod.rs`, `messages.rs`, `models.rs`, `shared_memory.rs` | finding and running plugins, what is said, their models, the common memory |
| `setup/` | loading down and starting Ollama |
| `test_fixtures.rs` | pictures that the tests draw for themselves |
| `layered/` | Photoshop (`psd.rs`), Krita and OpenRaster (`zipped.rs`), GIMP (`gimp.rs`, `blend.rs`) |

### `plugins/`

Each folder has a `plugin.toml`, which says what the plugin can do, and a `main.rs` with the talk. What each does: [For developers](en.md#a-first-plugin). Three things are not obvious:

- `document-host` is no plugin but the common part of `pdf-djvu` and `text-documents`.
- `cloud-services` is built from the sources of `ai-assistant` and `ai-image-edit`. Only the two files with `limits` in their name are its own; they say where a plugin may connect to. So the plugins for this computer have no address in the internet in them.
- `example-program` and `example-library` do the same thing in the two possible ways.

### `ui/`

`main.slint` is the main window and by far the largest file: menus, toolbar, canvas, keys. `tr.slint` has the texts used from Rust, and the colours. `settings_window.slint` has only what the viewer adds to the common settings window. Every other file is one window, panel or card, with the same name as its file in `src/app/` where there is one; its first lines say which.

### The rest

| Where | What |
|---|---|
| `build.rs` | turns `ui/` into Rust code, builds the translations in, compiles the few lines of C++ for Qt, adds the icon and the description of the exe on Windows (`build_windows.rs`, also for the plugins) |
| `lang/` | the translations |
| `tools/` | packing the program for each system |
| `tests/fixtures/` | answers of the KDE desktop for the tests (layouts of monitors) |
| `.github/workflows/build.yml` | tests and packages for all systems |
