# ExoImageViewer

[Magyar](README.hu.md)

![The main window, half light and half dark](docs/pictures/main-en.webp)

A fast image viewer for Linux, Windows and macOS. Open a photo, go through the folder, crop, improve, draw on it, convert it: all in
one program, without installing anything.

- **Fast.** Written in Rust, without a browser inside. The next pictures are loaded ahead, so paging does not wait. [Measured](#how-fast-is-it)
- **Configurable.** Choose the buttons of the toolbar and their order, light or dark, what the mouse wheel does, which bars are seen. Or hide everything but the picture.
- **Compatible.** JPEG, PNG, WebP, GIF, APNG, TIFF, HEIC of iPhones, AVIF, JPEG XL, SVG, Photoshop (PSD), PDF, DjVu, RAW photos and more; Word, Excel, e-books and texts with a plugin that is loaded on request; videos with the mpv of your system.
- **Cross-platform.** The same program on Linux, Windows and macOS, with the look of the system. English, German and Hungarian.
- **Free and open source.** GPL-3.0, no advertising, no account, no data collection. It uses the network only when you press a button that needs it.

**User guide:** [English](docs/guide/en.md) · [Magyar](docs/guide/hu.md) · [Deutsch](docs/guide/de.md)

| Improving a picture | Drawing on a picture | Many pictures at once |
|---|---|---|
| ![Improving a picture](docs/pictures/adjust-en.webp) | ![Drawing on a picture](docs/pictures/draw-en.webp) | ![Many pictures at once](docs/pictures/batch-en.webp) |

| Drawing something else into a painted part, with a model on your own computer | Sixteen skins |
|---|---|
| ![Drawing something else into a painted part, with a model on your own computer](docs/pictures/change-en.webp) | ![Sixteen skins](docs/pictures/skins-en.webp) |

## How fast is it?

![The measured times](docs/pictures/speed-en.svg)

| 24 megapixel photos | Time |
|---|---|
| from starting the program until the photo is there | 195 ms (183 to 207, five starts) |
| next photo, already loaded | 8 ms (6 to 17, eleven photos) |

Measured with version 0.13 on a laptop (Core 7 240H) in a virtual Linux; the refresh of the screen comes on top. `EXOIMAGEVIEWER_TIMING=1 exoimageviewer photo.jpg`
shows the times on your own computer.

## What it can do

**Viewing**

- Next and previous picture with the arrows, PageUp and PageDown, the mouse wheel or a click in the thumbnail strip
- Folder tree on the left, with your favourite folders on top
- Thumbnail strip along the bottom of the window; drag its edge to make the pictures larger
- Fit to the window, fit to the width, actual size, 100 to 900 % with the keys 1 to 9, magnifier at the mouse
- Full screen, or only the picture without any bars
- Pictures are loaded ahead, within a memory limit you set
- Animations (GIF, APNG, WebP): stop, go frame by frame, or drag the slider to any frame
- PDF and DjVu page by page, and their text
- Word, Excel, PowerPoint, OpenDocument, EPUB, HTML and text files (a plugin of 9 MB, loaded on request)
- Title, description and tags of a photo from a language model of your own (Ollama, LM Studio, Lemonade; one button sets up Ollama with a model); summaries of documents, answers about them, and explained screenshots
- Enlarging 2× and 4×, removing the background, objects and noise, selecting the subject, and reading text with AI, on your own computer (the models are loaded on request)
- Drawing something else into a painted part of the picture, with a model in ComfyUI (which the program can set up for you), Lemonade, stable-diffusion.cpp, Automatic1111 or Forge
- Videos (needs mpv): a quick silent run through the whole video while paging, playback with sound tracks and subtitles, and any frame as a picture
- Sidebar: histogram, camera, exposure, place on the map, description, tags and rating
- Compare two pictures, with the differences marked in red
- The bytes of a file (HEX), with its parts in colour; they can also be changed
- Encrypt files and folders with a password (in the format age), or hide them in pictures; encrypted pictures are shown and edited like the others, decrypted only in the memory

**Editing**

- Crop, resize, rotate, flip, straighten; JPEG files are rotated and cropped without loss of quality
- Light, contrast, colours, levels, curves, or improve with one click
- Draw arrows, lines, frames, text, speech bubbles, numbers and other pictures; hide something for good with a solid bar
- Put any program on the toolbar as a button of your own
- Other colours and icons with skins; sixteen come with it, and making one needs no programming ([docs/skins.md](docs/skins.md))
- Filters, watermark, red-eye removal, optimizing a photographed document (straight, flat, white), developing RAW
- Make an animation from pictures, or change one
- Write description, tags and rating into the file

**Many pictures at once**

- Resize, convert, improve, rotate, watermark, rename and remove the position in one go
- Save the steps as a recipe and run it again, also from the command line

**Screenshots**

- All monitors at once in their real pixels, one monitor, a window, an area or a fixed rectangle
- Stand by next to the clock and save a picture with every press of the keys, or take one every few seconds

**Files and system**

- Copy or move to ten favourite folders with one key, rename, move to the trash
- "Open with" other programs, print with a preview, set as wallpaper
- Runs from any folder. On request it adds itself to the start menu and to "Open with"
- Updates itself when you ask it to

## Download

On the [releases page](https://github.com/JoeSz/ExoImageViewer/releases/latest):

| System | File |
|---|---|
| Windows 10 / 11 | `exoimageviewer-VERSION-windows-x86_64.zip` |
| Linux, with the Qt 6 of the system | `exoimageviewer-VERSION-linux-x86_64.tar.gz` |
| Linux, everything in one file | `exoimageviewer-VERSION-linux-x86_64.AppImage` |
| macOS (Apple / Intel) | `exoimageviewer-VERSION-macos-arm64.zip` / `…-x86_64.zip` |

- **Windows:** unpack the `.zip` and start `exoimageviewer.exe`. The single `.exe` is the same program without the plugins (videos, AI).
- **Linux:** unpack the `.tar.gz` and start `exoimageviewer`; `exoimageviewer.app` and `plugins` have to stay beside it. The AppImage has to
  be made executable first (`chmod +x FILE`). Both need glibc 2.41 or newer (Debian 13, Fedora 42, Ubuntu 25.04,
  Arch …). If Qt 6 is missing, a window tells what to install.
- **Windows, macOS:** the files are not signed. The system may ask at the first start; Windows with Smart App Control may
  refuse to start it. The macOS version is built automatically and nobody has tried it yet.

### Plugins

A plugin is a program of its own, so it is a different file on every system. You need not choose: each download above has the plugins
for its system in it, and the program loads the rest itself.

| Plugin | How it gets there |
|---|---|
| Video player, AI image tools, AI assistant, AI image editor, cloud services (OpenAI with a key, your ChatGPT plan), encrypting and hiding files, PDF and DjVu | in every download, only not in the single `.exe` |
| Text documents (Word, Excel, PowerPoint, e-books …) | **Settings → Plugins → Load down**. The files `text-documents-SYSTEM.zip` on the releases page are for this button, you need not load them yourself |
| Plugins of others | the one for your system, unpacked into the folder that **Settings → Plugins → Open folder** shows |

## Building

Arch Linux:

```bash
sudo pacman -S --needed rustup base-devel clang cmake pkgconf qt6-base qt6-svg qt6-wayland libjpeg-turbo
rustup default stable
QMAKE=/usr/bin/qmake6 cargo build --release
tools/pack-linux.sh          # dist/linux/exoimageviewer/ (the program) and the .tar.gz
```

While working on it: `cargo build`, then `target/debug/exoimageviewer` (on Linux `cargo run` alone does not put the program library
beside the starter).

Debian, Windows, macOS and the AppImage: see [.github/workflows/build.yml](.github/workflows/build.yml).

## Source

- `ui/*.slint`: the windows; `ui/tr.slint`: texts used from Rust.
- `src/lib.rs` starts the program, `src/app.rs` connects the windows, `src/main.rs` and `src/starter.rs` are the file that is clicked.
- `lang/LANGUAGE/LC_MESSAGES/exoimageviewer.po`: translations, compiled into the program.
- `plugins/`: the video player (`plugins/video-player`), the AI image tools (`plugins/image-ai`), the AI assistant (`plugins/ai-assistant`), the AI image editor (`plugins/ai-image-edit`), the services in the internet (`plugins/cloud-services`; no other part can send a picture there) and the one that encrypts and hides files (`plugins/secret-files`), built with the program, the one that is loaded on request (`plugins/text-documents`), and two examples of a plugin; how to write one: [docs/plugins.md](docs/plugins.md).
- `skins/`: the skins that come with the program, only colours and SVG icons (from whom they are: `LICENSE.txt` in each folder); how to make one: [docs/skins.md](docs/skins.md).
- `docs/guide/*.md`: the user guide. `exoimageviewer --write-guide docs/guide` makes the web pages out of it.

## License

GPL-3.0-or-later ([LICENSE](LICENSE)). The Papirus icons are under GPL-3.0 ([ui/icons/papirus](ui/icons/papirus)). The Hungarian word stems of the text reader (`plugins/image-ai/hungarian.words`) come from Magyar Ispell by László Németh and Ferenc Godó, under MPL 2.0 or LGPL 3 or later.
