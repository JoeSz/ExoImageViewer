# ExoImageViewer

English · [Magyar](README.hu.md) · [Deutsch](README.de.md)

![The main window, half light and half dark](docs/pictures/main-en.webp)

A fast image viewer for Linux, Windows and macOS. Open a photo, go through the folder, crop, improve, draw on it, convert it: all in
one program, without installing anything.

### [📖 User guide](docs/guide/en.md) · [🛠 For developers](docs/developer/en.md) · [⬇ Download](#download)

- **Fast.** Written in Rust, without a browser inside. The next pictures are loaded ahead, so paging does not wait. [Measured](#how-fast-is-it)
- **Configurable.** Choose the buttons of the toolbar and their order, light or dark, one of seventeen skins, what the mouse wheel does, which bars are seen. Or hide everything but the picture.
- **Compatible.** JPEG, PNG, WebP, GIF, APNG, TIFF, HEIC of iPhones, AVIF, JPEG XL, SVG, Photoshop (PSD), Krita, GIMP, PDF, DjVu, RAW photos and more; Word, Excel, e-books and texts with a plugin that is loaded on request; videos with the mpv of your system.
- **Private.** The AI functions run on your own computer. Nothing goes into the internet unless you press a button for it.
- **Free and open source.** GPL-3.0, no advertising, no account, no data collection. English, German and Hungarian.

## What it looks like

| Everything at hand: folders, thumbnails, all about the photo | Light, contrast, colours, curves |
|---|---|
| ![Folder tree, thumbnail strip and sidebar](docs/guide/pictures/window-en.webp) | ![Improving a picture](docs/pictures/adjust-en.webp) |
| **Arrows, speech bubbles, numbers, solid bars** | **Many pictures in one go** |
| ![Drawing on a picture](docs/pictures/draw-en.webp) | ![Batch processing](docs/pictures/batch-en.webp) |
| **What is different between two pictures** | **Animations from your pictures** |
| ![Two pictures, the differences are red](docs/guide/pictures/compare-en.webp) | ![Making an animation](docs/guide/pictures/animation-en.webp) |
| **Drawing something else into a painted part, on your own computer** | **Seventeen skins** |
| ![Before and after](docs/pictures/change-en.webp) | ![Four of the skins](docs/pictures/skins-en.webp) |

## What it can do

The headings lead to the detailed description in the [user guide](docs/guide/en.md).

| | |
|---|---|
| **[Viewing](docs/guide/en.md#keys-and-mouse)** | Paging with keys, wheel or thumbnail strip, folder tree, zoom from fit to 900 %, magnifier, full screen, only the picture without any bars; histogram, camera, exposure and the place on a map |
| **[Comparing](docs/guide/en.md#comparing-two-pictures)** | Two pictures side by side or in turn, the differences marked in red |
| **[Editing](docs/guide/en.md#editing)** | Crop, resize, rotate, straighten (JPEG without loss), light, colours, curves, one-click improvement, filters, selective focus, red-eye removal, watermark, RAW photos |
| **[Drawing](docs/guide/en.md#editing)** | Arrows, frames, text, speech bubbles, numbers, other pictures, and a solid bar that hides something for good |
| **[Documents](docs/guide/en.md#animations-documents-and-raw)** | PDF and DjVu page by page with their text; Word, Excel, PowerPoint, e-books; a photographed page made straight, flat and white |
| **[Animations](docs/guide/en.md#making-an-animation) and [videos](docs/guide/en.md#videos)** | GIF, APNG and WebP frame by frame, made from pictures or changed; videos with sound tracks and subtitles, any frame as a picture |
| **[AI on your computer](docs/guide/en.md#improving-pictures-with-ai)** | Enlarge, remove the background, objects or noise, select the subject, read text; title, description and tags, answers about pictures and documents; draw something else into a painted part |
| **[Description and data](docs/guide/en.md#editing)** | Title, tags, rating and camera data, changed in the file itself, or taken out of it |
| **[Many pictures at once](docs/guide/en.md#batch-processing)** | Fifteen steps in any order, new names, recipes; also from the [command line](docs/guide/en.md#command-line) |
| **[Screenshots](docs/guide/en.md#screenshots)** | All monitors in their real pixels, a window, an area, a series; ready next to the clock |
| **[Encrypting and hiding](docs/guide/en.md#encrypt-and-hide)** | Files and folders with a password (format age), files hidden in pictures; encrypted pictures are shown and edited, decrypted only in the memory |
| **[Files](docs/guide/en.md#files-other-programs-small-helpers)** | Ten favourite folders with one key, rename, trash, “Open with”, [printing](docs/guide/en.md#printing) with a preview, wallpaper, the bytes of a file |
| **[Settings](docs/guide/en.md#the-settings-page-by-page)** | Toolbar, buttons of your own, skins, size of the letters, an icon beside the clock, file types, plugins |

## How fast is it?

![The measured times](docs/pictures/speed-en.svg)

| 24 megapixel photos | Time |
|---|---|
| from starting the program until the photo is there | 195 ms (183 to 207, five starts) |
| next photo, already loaded | 8 ms (6 to 17, eleven photos) |

Measured with version 0.13 on a laptop (Core 7 240H) in a virtual Linux; the refresh of the screen comes on top. `EXOIMAGEVIEWER_TIMING=1 exoimageviewer photo.jpg`
shows the times on your own computer.

## Download

On the [releases page](https://github.com/JoeSz/ExoImageViewer/releases/latest):

| System | File |
|---|---|
| Windows 10 / 11 | `exoimageviewer-VERSION-windows-x86_64.zip` |
| Linux, with the Qt 6 of the system | `exoimageviewer-VERSION-linux-x86_64.tar.gz` |
| Linux, spare: everything in one file | `exoimageviewer-VERSION-linux-x86_64.AppImage` |
| macOS (Apple / Intel) | `exoimageviewer-VERSION-macos-arm64.zip` / `…-x86_64.zip` |

- **Windows:** unpack the `.zip` and start `exoimageviewer.exe`. The single `.exe` is the same program without the plugins (videos, AI).
- **Linux:** unpack the `.tar.gz` and start `exoimageviewer`; `exoimageviewer.app` and `plugins` have to stay beside it. It needs Qt 6.8 or
  newer from the system: tried on Ubuntu 26.04, Fedora 44 and Arch. If something is missing, a window
  tells what to install.
- **AppImage:** only for when the normal program does not start; it brings its own Qt. Make it executable first (`chmod +x FILE`).
- **Windows, macOS:** the files are not signed. The system may ask at the first start; Windows with Smart App Control may
  refuse to start it. The macOS version is built automatically and nobody has tried it yet.

The program runs from any folder. On request it adds itself to the start menu and to “Open with”, and updates itself when you ask it to.

### Plugins

Each download has the plugins for its system in it; only the single `.exe` has none. They can be switched off one by one.

| Plugin | How it gets there |
|---|---|
| Video player, AI image tools, AI assistant, AI image editor, cloud services (OpenAI with a key, your ChatGPT plan), encrypting and hiding files, PDF and DjVu | in every download |
| Text documents (Word, Excel, PowerPoint, e-books …) | **Settings → Plugins → Load down** |
| Example plugin, for those who want to write one | in every download, **switched off** until you turn it on |
| Plugins of others, or your own | into the folder that **Settings → Plugins → Open folder** shows; how to write one: [for developers](docs/developer/en.md#a-first-plugin) |

## For developers

**[Building it](docs/developer/building.en.md)** on Ubuntu, Fedora and Arch, step by step · **[the source code](docs/developer/code.en.md)**: what is where · **[for developers](docs/developer/en.md)**: the overview, testing, a first plugin. How to add something to it: [plugins](docs/plugins.md) in any language, [skins](docs/skins.md) without programming, [translations](docs/developer/en.md#texts-and-languages); what has changed: [CHANGELOG.md](CHANGELOG.md).

It belongs together with [ExoImageBrowser](https://github.com/JoeSz/ExoImageBrowser) (sorting and searching photos) and [ExoMotion](https://github.com/JoeSz/ExoMotion) (videos and screen recording). Each of them works alone, too.

## License

GPL-3.0-or-later ([LICENSE](LICENSE)). The Papirus icons are under GPL-3.0 ([ui/icons/papirus](ui/icons/papirus)). The Hungarian word stems of the text reader (`plugins/image-ai/hungarian.words`) come from Magyar Ispell by László Németh and Ferenc Godó, under MPL 2.0 or LGPL 3 or later.
