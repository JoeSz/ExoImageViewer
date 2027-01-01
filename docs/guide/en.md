# ExoImageViewer: user guide

Languages: English · [Magyar](hu.md) · [Deutsch](de.md)

ExoImageViewer is a fast image viewer for Linux, Windows and macOS. It shows pictures, animations and documents, crops, improves and converts them, draws on them, and takes screenshots of all monitors.

![The main window with the sidebar](pictures/main-en.webp)

## First steps

Open a picture in one of these ways: double click it in the file manager, drag it into the window, click the dashed field of the empty window or press **Ctrl+O** to choose a file, or start `exoimageviewer picture.jpg`. A folder works too: its first picture is shown. The other pictures of the folder are then one key press away.

To see the program in the menu of the system and in "Open with", go to **Tools → Settings… → System → Integrate into the system**. On KDE this is also needed for the screenshot of all monitors. Nothing is installed; the same button removes it again.

## The window

![The window with everything switched on: folder tree, thumbnail strip, sidebar](pictures/window-en.webp)

Everything around the picture can be switched on and off, in the menu **View** or with a button of the toolbar:

| Part | What it is for |
|---|---|
| **Menu bar**, **toolbar** | all functions; you choose the buttons yourself (**Settings → Toolbar**) |
| **Folder tree** (**F9**), left | goes to other folders, your favourites on top |
| **Thumbnail strip** (**G**), below | the pictures of the folder in one row |
| **Sidebar** (**Alt+Enter**), right | three tabs, see below |
| **Status bar** | name, number in the folder, size of the file, pixels, aspect ratio, date; at its right end the zoom |

The three tabs of the sidebar:

- **Information:** histogram, description with tags and rating, everything about the file, the camera and the exposure, and the place where a photo was taken. **Load map** shows it on a small map; only then a map server is asked. **Copy all** puts the whole list on the clipboard.
- **Adjust:** light, contrast, colours, levels and the curve. You see the result at once, it stays with **Apply**.
- **Effects:** blur, pixelate, sharpen, selective focus.

In the menu **View** you also find: **Always on top**, **Frame around the image**, the type, position and date written on the picture, what is seen behind **transparent areas**, and light or dark **colours of the program**.

## Keys and mouse

| Key | What it does |
|---|---|
| **→ ↓ PageDown**, **← ↑ PageUp** | next, previous picture |
| **Home**, **End** | first, last picture |
| **+**, **-** | zoom |
| **Ctrl+F**, **Ctrl+W** | fit to the window, fit to the width |
| **Ctrl+H** | actual size, again: fit |
| **1 … 9**, **0** | 100 % … 900 %, the whole picture |
| **Z** held down | magnifier at the mouse |
| **F11** | full screen, without the bars (**F10** shows the menu bar there too) |
| **F5** | read the folder and the picture again |
| **Ctrl+C**, **Ctrl+V** | copy the picture (or the selected part), show the picture of the clipboard |
| **Ctrl+S**, **Ctrl+Shift+S** | save, save as |
| **Ctrl+Z**, **Ctrl+Y** | undo, redo |
| **R**, **L** | rotate right, left |
| **H**, **V** | flip horizontally, vertically |
| **T** | adjust light and colours |
| **D** | draw |
| **C** | compare two pictures |
| **B** | batch processing |
| **G** | thumbnail strip |
| **F9** | folder tree on the left |
| **Ctrl+Shift+X**, **Ctrl+Shift+R** | crop to the selection, resize |
| **Ctrl+U**, **Ctrl+Shift+U** | fine rotation, optimize a document |
| **A** | what is seen behind transparent areas |
| **F2**, **Delete** | rename, move to the trash |
| **Ctrl+1 … Ctrl+0**, **Alt+1 … Alt+0** | copy, move the file into a favourite folder |
| **Ctrl+E** or **F4** | edit in another program |
| **Ctrl+Shift+B** | image browser: ExoImageBrowser jumps to the same picture, other programs get the folder (Settings → General) |
| **Ctrl+P** | print |
| **Alt+Enter** | properties panel |
| **Ctrl+Shift+H** | the bytes of the file (HEX) |
| **Ctrl+M** or **F10** | show the menu bar again |
| **Alt** + underlined letter | open a menu, for example **Alt+F** for File |
| **Ctrl+,** | settings |
| **F1** | this guide |
| **Esc** | close what is open; with nothing open: quit, or back to the icon beside the clock (can be switched off in the settings) |

The mouse: the wheel goes to the next picture, **Ctrl** + wheel zooms (the settings can swap the two). Drag with the left button to move the picture, with the right button to select a part of it. The place and size of the selection can also be typed as numbers in the status bar. The slider at its right end zooms, too: its middle is 100%. If it is not clear what a part of the status bar shows, rest the mouse on it. A plain right click opens a menu with the most used actions and the **Open with** list.

**The form of the selection** is chosen in the menu of the right mouse button and in the menu **Image**: rectangle, **ellipse** or **freehand** (draw around the part with the right button). **Shift** while dragging makes a square or a circle. **Correcting a selection:** hold **Ctrl** and the right button and draw around the part that is wrong. Begun outside of the selection it is added, begun inside it is taken away. When you crop or copy, what is outside of the form becomes transparent, so save as PNG or WebP. Blur, pixelate, sharpen and removing noise only work inside of the form. There is also a button for it: **Settings → Toolbar**.

At the end of a folder the program says that this is the last picture. To go on with the first one: **Settings → General → After the last image, start again with the first**. The **Settings → File types** page switches off the types you do not want to see when paging, videos one by one, too. Click a type to add **further endings** to it (for example `jps` to JPEG): such files are then treated in the same way.

The buttons of the toolbar can be chosen: right-click on it → **Choose the buttons…**, or **Settings → Toolbar**. Tick what you want to see (saving under another name, printing, undo, resizing and more are hidden at first), and drag the lines into the order you like (or move the chosen one with **Up** and **Down**). In a narrow window the buttons that do not fit are in the list behind **»**.

**Buttons of your own:** **Settings → Toolbar → Add a button…** puts any program on the toolbar. Choose the program; its name and icon are taken from it (or choose a picture of your own). In the arguments `{file}` stands for the shown file and `{folder}` for its folder; without them the program starts without a file. The new button comes to the end of the list: drag it to its place. The pencil changes it, the bin removes it.

To see nothing but the picture: the button **Only the picture** (also in the **View** menu) hides the menu bar, the toolbar, the status bar, the sidebar and the thumbnail strip with one click. To get them back, right-click on the picture; **Show the bars again** is at the top. Exactly those come back that were there before, even if you closed the program in between.

**Folder tree:** **F9**, **View → Folder tree** or the button in the toolbar shows the folders of the computer on the left. Your favourite folders come first (**Settings → Favourite folders**), then your own folder and the drives. Click a folder to see its pictures; the triangle or a double click opens it. The tree always marks the folder whose pictures you see. Drag its edge to make it wider. New folders appear after **F5**.

**Thumbnail strip (G):** one row with the pictures of the folder at the bottom, as wide as the window (button in the toolbar, or **View → Thumbnail strip**). Click a picture to see it; the wheel or the bar below the pictures moves the row. Drag the upper edge of the strip to make the pictures larger or smaller; a double click on it brings back the usual size.

## Comparing two pictures

![Two pictures side by side, the differences are red](pictures/compare-en.webp)

**C** (or **View → Compare two images**) shows this picture and the next one together.

- **Side by side**, or **In turn** at the same place: **Space** changes between them, so you see even small differences.
- **Move together:** zoom and position are the same in both. **Fit** shows both pictures as a whole again.
- **Differences (D)** paints every pixel that differs red and says how many percent that are. The **Tolerance** leaves out the faint noise of JPEG files. The pictures themselves are not changed.
- The arrows beside each picture put another one in its place, and **Move this to trash** throws away the worse one.

## Editing

![Drawing on a picture](pictures/draw-en.webp)

- **Crop:** select a part with the right mouse button, then **Ctrl+Shift+X**. The numbers of the selection in the status bar can be typed, too.
- **Resize… (Ctrl+Shift+R):** width and height in pixels; **Keep proportions** changes the other side with it.
- **Rotate and flip:** **R**, **L**, **H**, **V**. **Fine rotation… (Ctrl+U)** makes a crooked horizon straight, in steps of a tenth of a degree; the corners are cut off, transparent, or filled with a colour.
- **Improve image…** looks at the picture and corrects light, contrast, haze and colours by itself: **Natural**, **Wow** (like a postcard) or **Dark photo** (this one can smooth the noise, too). The strength can be set.
- **Text…** and **Watermark…** put a text or a picture (for example a PNG with your logo) into a corner, the middle or any place: font, size, colour, opacity and background. **Save as default** keeps it for the next time, and for batch processing.
- **Filters:** grayscale, sepia, negative, darker, lighter.
- **Blur, pixelate, sharpen** are in the tab **Effects** of the sidebar. With a selection only that part changes.
- **Draw (D):** arrows, lines, frames, ellipses, marker, pen, text, speech bubbles, numbers, a solid bar to hide something, an eraser, a fill, and other pictures. Every element can be changed until you press **OK**, and all but a fill can be moved too. The **round handle** above the selected element turns it (**Shift**: in steps of 15 degrees), or type its angle; this works for arrows, pictures and text as well. A picture comes in with the button, with **Ctrl+V** or by dropping a file.
- **Speech bubble:** press on what you explain, pull the bubble away from there, and type the text. A long text gets several lines by itself. When you drag the box, the tip stays where it is; the tip has its own handle. Without **Filled** the bubble is white with a coloured edge.
- **Eraser:** makes the picture, and what was drawn so far, transparent. JPEG has no transparency: there the background colour chosen for saving takes its place.
- **Fill:** click an area, and the connected part of a similar colour gets the chosen colour. The **Tolerance** slider sets how similar it has to be; an area that is already filled follows it.
- **Adjust (T):** light, contrast, colours, levels and curves. **Image → Improve image…** does it by itself.
- **Optimize document…** makes a photographed page rectangular, and white if you like: the shadows go. **A bent or crumpled page** (an open book, a crumpled bill): the button **Flatten a bent page (AI)** in the same panel makes the whole page flat. Its model has to be loaded once (32 MB, **Image → AI → Models…**). After that you can cut the edge off with the corners and choose white paper. **Cancel** takes the flattening back, too. It works best when all four edges of the page are in the picture.
- **Description, tags, rating:** **Edit** on the description card of the sidebar (**Alt+Enter**). They are written into the file itself (JPEG, PNG, WebP, TIFF), so other programs see them, too; the picture is not changed. On Linux, Dolphin gets them as well. Tags found by an AI program have another colour.
- **What an AI program has found:** The description card also shows what programs such as photo-describe have written into the picture: a second language, the names of the place, whether it is one of a series. With **Settings → View → Also use the database of photo-describe** a card of its own adds what stands only in the database of that script (the text in the picture, the kind of picture, similar pictures). What stands in the picture always comes first, and the database is only read.
- **The data of a photo (EXIF):** **Edit** in the “Details” card, in the same place. You can change when it was taken, the location, camera, lens, exposure time, comment, and all other texts and numbers. If the clock of the camera was wrong, **−1 hour** and **+1 hour** move the time. For the location you can paste a position or the address of a map page. **Remove the location** and **Remove all data** ask first, because they cannot be undone. It works for JPEG, PNG, WebP and TIFF files; the picture itself does not change.
- **Develop RAW…**, **Red-eye removal…**, **Text…**, **Watermark…** and the filters are in the menu **Image**.
- **Red-eye removal…** (menu **Image**): click on the red pupil, or press **Automatic (AI)**. It looks for faces and corrects only the eyes that are red. Every eye can be undone by itself. The button needs a small model (0.2 MB), which is loaded down when you ask for it in **Settings → AI image tools**. The picture does not leave your computer.
- **Selective focus…** blurs the background and leaves one part sharp, like a lens with a large aperture. Select with the right mouse button what shall stay sharp; an ellipse or a freehand form looks best. Without a selection the middle of the picture stays sharp. **Soft edge** says how slowly the sharp part turns into the blurred one. The button **Select the subject (AI)** draws the line around what the picture is about by itself.
- **While you draw**, light, colours and effects of the side panel can be used, too. To select a part for an effect, drag with **Shift** and the right button, or press the button **Select an area** of the drawing panel.

![Selective focus: only the chosen part stays sharp](pictures/focus-en.webp)

**Saving:** **Ctrl+S** writes over the file after asking, **Ctrl+Shift+S** makes a new one in another place or format. The program asks before unsaved changes would be lost. Camera data, description and colour profile are kept. For **Save as** it can ask for the quality each time, or always use the values from **Settings → Saving**.

The menu entry, icon or key that opened an editing panel closes it again as long as you have not changed anything.

![Light and colours in the side panel](pictures/adjust-en.webp)

![Editing the description, tags and rating](pictures/notes-en.webp)

JPEG files that are only rotated, flipped or cropped are saved without loss of quality. To hide passwords or names use the solid bar, not blur or pixels: those can sometimes be undone.

## Animations, documents and RAW

GIF, WebP and APNG animations play by themselves. **Space** stops them, **,** and **.** go frame by frame. When the mouse moves over the picture, a line appears at its lower edge: drag the round knob to go to any frame, back and forth. **Tools → Make an animation…** builds one from pictures or changes an existing one.

![A PDF file, page by page](pictures/document-en.webp)

PDF and DjVu files are shown page by page. Change the page at the bottom of the window or with **Shift + wheel**; **Ctrl+G** goes to a page. The wheel alone goes to the next file, as everywhere. A page can be saved as a picture or printed.

**The text of a document:** **Edit → Text of the page…** and **Text of the whole document…** put the text into a window, where you can copy or save it. If a page has no text of its own (a scan), the **AI image tools** read it from the picture; they need the model "Read the text" for that.

**Texts, office files, e-books:** the plugin **Text documents** is loaded with one button: **Settings → Plugins**. It shows:

- Word, Excel, PowerPoint (also the old ones), OpenDocument (LibreOffice), RTF
- EPUB, FB2, and MOBI without copy protection
- HTML, Markdown, CSV, TXT, XML, JSON, INI, YAML, TOML

This is for a quick look: you see the text, the tables and the pictures, but the layout may differ from the original, also that of PowerPoint slides. Of a long table the first 20,000 rows are shown. Nothing in the files is run, and nothing is loaded from the internet.

TXT, HTML, XML and the other plain texts are left out when paging, so that they do not come between the pictures. Switch them on one by one in **Settings → File types → Documents**. A file that you open directly is always shown.

RAW photos (CR2, CR3, NEF, ARW, RAF, ORF, RW2, DNG) are shown at once and can be developed in the menu **Image**.

### Making an animation

![The window for animations](pictures/animation-en.webp)

**Tools → Make an animation…** makes one from single pictures; **View → Animation → Edit this animation…** opens the one you see.

1. Put pictures in with the buttons at the top, or drop them into the window. An animation is taken apart into its frames.
2. Bring them into the right order. Selected frames can be duplicated, removed, turned round (**Backwards**) or played **There and back**.
3. Choose the **time of a frame**, for all or only for the selected ones, and how often it repeats.
4. If you like: rotate, flip, a largest width and height, or cut all frames to the part that you draw with the mouse.
5. Choose the format: **GIF** opens everywhere but has only 256 colours in a frame, **APNG** has all colours and is larger, **WebP** gives the smallest file. The window says about how large the file will be.

**Save the frames as pictures…** goes the other way: every frame becomes a file of its own.

## Videos

Videos (MP4, MKV, WebM, MOV, AVI and more) lie between the pictures of a folder. The plugin **Video player** plays them; it comes with the program and uses **mpv** of your system. Without the plugin or mpv, videos are left out when paging, and everything else stays as it is. **Settings → Status** shows whether both were found and how to get mpv: a button there installs it (Linux) or loads it (Windows, 55 MB). **Settings → Plugins** switches the plugin off.

Fedora leaves out some kinds of video, among them HEVC, which many phones record. The program then says so, and a button adds them from the package source RPM Fusion.

- When you page to a video, a still picture of it is seen at once. If you stay for a second, the video runs through quickly without sound: 30 places, four in a second. A video of up to 10 seconds simply plays. To switch that off: **Settings → File types**.
- **Space** or a click on the video plays it from the start, with sound. **Space** or a click again pauses it. At the end it goes back to the start. The line at the lower edge of the picture goes to any place; the square goes back to the start.
- **↑** and **↓** go 5 seconds on or back (with **Shift** a minute). **Shift** with **←**, **→** or the wheel jumps 10 seconds, **Ctrl** with them a minute. **,** and **.** go to single frames, **M** switches the sound off and on. **←**, **→** and the wheel alone go to the next file as always.
- The **right mouse button** opens the menu of the video: play, stop, sound track, subtitles, this frame in a new window, open with another program.
- The **camera** opens the frame you see as a picture, with everything you can do with one. The button beside it opens it **in a new window**: the video stays where it is, so you can take the next frame. **Ctrl+C** copies the frame, **Save as** saves it.

## Improving pictures with AI

**Image → AI** works with small neural networks: they enlarge and fill in the missing details, take the background away, remove an object, clean a noisy picture, or read the text in it. Everything happens on your computer, the picture goes nowhere.

1. Open **Image → AI → Models…** and press **Load down**. The program loads nothing by itself. The engine that runs the models comes with the first one (about 20 MB).
2. The menu then shows what this model can do.

- **Enlarge, fast** (5 MB): soon done, but fine parts (grass, leaves, distant houses) become a little smooth.
- **Enlarge, detailed** (67 MB): those stay beautiful, too, but it is much slower. Without a graphics card a large photo can take many minutes; the time left is shown over the picture, and **Esc** stops it.
- **2×** and **4×**: the width and the height both become that many times larger. The result is one step, **Ctrl+Z** takes it back.
- The model **makes up** the details. That is fine for a nice picture, but an unreadable number plate or a tiny face does not become a true one.
- **Remove the background** (123 MB): only what the picture is about stays, the rest becomes transparent. It works best with clear photos (a thing, a person, a car); if the background has the same colour as the thing, it can be wrong. Save as PNG or WebP, a JPEG cannot be transparent. Without a graphics card it needs about 4.5 GB of free memory.
- **Select the subject** (the same model): the selection follows the outline of the thing exactly and leaves out its holes. Then do with it what you like: selective focus, blur, crop, copy. If there are several things in the picture, first draw a rectangle around the one you want. The **Effects** panel has a button for it, too.
- **Remove an object** (208 MB): a panel opens at the bottom. Paint over the object with the left mouse button, or draw a line around it, then press **Enter**. The program works out what could be behind it. Paint over its shadow, too. The panel stays open for the next one; **Ctrl+Z** first takes back the marks, then what was removed. The right mouse button moves the picture, the wheel zooms. Smaller objects go without a trace, with a very large one the new part can be a little blurred.
- **Noise and JPEG faults** (77 MB): takes away the grain of photos made in the dark and the blocks of strongly compressed JPEG files. **Gentle** leaves a little grain, which looks more natural. If you first **select a part** with the right mouse button, only that is cleaned, and it is done much sooner: without a graphics card a large photo takes several minutes.
- **Read the text** (82 MB): finds and reads the text in the picture, also at an angle or upright, and shows it in a window from which it can be copied. Columns come one after the other, tables row by row. With a selection only that part is read. It is meant for languages with Latin letters, not for handwriting, and important numbers should always be checked.
- With a suitable graphics card it works on that, otherwise on the processor. At the end the status bar says which one it was. On the page **Settings → Plugins → AI image tools** you can choose the processor, and the **folder of the models**. Normally it is `models` with the data of the program (**Settings → Storage**). If the data are beside the program, carry the whole folder to another computer, and the models are there, too.

### Change a part

![Before and after: a lighthouse where it was painted over](pictures/change-en.webp)

**Image → AI → Change a part…** draws something else where you paint over the picture: a church in place of the hut, a cat on the empty bench. Paint over the part with the left mouse button or draw a line around it, write what shall be there, and press **Draw it**. **Only what you have painted over changes**, every other pixel of the picture stays the same. If you do not like it, press **Undo** and ask again: it draws something a little different every time.

This needs a program that runs a model for drawing: [Lemonade](https://lemonade-server.ai), the server of [stable-diffusion.cpp](https://github.com/leejet/stable-diffusion.cpp) or [ComfyUI](https://github.com/Comfy-Org/ComfyUI), for example with the model FLUX.2 klein 4B. **Automatic1111**, **Forge** and **SD.Next** work, too, if they are started with the option `--api`.

**The easiest way:** the button **Set it up for me…** in **Settings → Plugins → AI image editor**. It shows how much is loaded and where to, and after your yes it loads ComfyUI with the model, sets it up and starts it. The download can be stopped; that of the model goes on where it was. One button removes it again.

If you have such a program already, start it and choose the model in the same place. Under **Starts with** you can enter the file that starts it: when it does not run, the panel has the button **Start it**, and with the check mark it starts by itself. What the viewer has started ends together with it. The field for your text can be drawn larger at its upper edge; **Enter** begins a new line, **Ctrl+Enter** draws. The entry is in the menu only when a model has been chosen.

**If your AI programs keep their models in a common folder** (for example `~/.ai/models`), the viewer finds it by itself and puts its models there, too: those of ComfyUI into `comfyui`, its own into `exoimageviewer`. What is there is not loaded again. The folder can be changed or switched off in **Settings → Plugins → AI image tools**. If your ComfyUI runs, but has no model for this, only the model is loaded.

ComfyUI needs three files for it in its folder `models`: FLUX.2 klein (`diffusion_models`), the text encoder Qwen3 (`text_encoders`) and `flux2-vae` (`vae`). You need not build a workflow, the program sends it. Nothing leaves your computer or your own network. Only if you allow it (see “Models in the internet”) can OpenAI or another service that works the same way be used with your own key; it gets the surroundings of what you have painted over.

### Title, description and tags from a language model

If **Ollama**, **LM Studio** or **Lemonade** runs on your computer with a model that understands pictures, it writes the title, the description and the tags of a picture.

**The easiest way:** the button **Set it up for me…** in **Settings → Plugins → AI assistant**. It shows how much is loaded and where to, and after your yes it loads Ollama with a model that understands pictures (Qwen3.5), sets it up and starts it. The download can be stopped and goes on later where it was. This Ollama starts when it is needed and ends together with the viewer; one button removes it again. If you have an Ollama of your own already, that one is used and nothing in it is changed. In the same place you can load any other model by its name on ollama.com.

1. Press **Describe with AI** in the **Description** card of the sidebar (or **Image → AI → Write a description…**). The first time the program looks for a running server and chooses a model.
2. The card shows how far it is: loading, describing in English, then translating, each with its time. From earlier runs it also knows how long this usually takes. You can go to other pictures meanwhile, and **Stop** ends it at any time.
3. The text comes into the fields for editing. **What you have written stays:** the words of the AI appear below it, and **Swap** exchanges them. Correct it, then **Save**. Without saving nothing goes into the file.

- **Where does the model run?** A sign in the card shows it: a green house = this computer, blue = your own network. An orange cloud = the internet. Such a model is only used if you allow it in the settings, and the sign is already on the button, before anything is sent.
- **Settings → Plugins → AI assistant:** the model that looks at the picture and the one that translates, the language, the size of the picture and what the model is asked. A larger picture gives a more exact description, but takes longer.
- **Question about the picture:** **Question…** in the Description card (or **Image → AI → Ask about the picture…**). Type what you want to know, such as “What kind of building is this?”. The answer can be copied or put into the description.
- **Translating a text:** **Translate** in the window with the text that was read, from a picture, a PDF or another document. **Original** brings the text back as it was read.
- **A telling file name:** **Name from AI** when you rename a file (**F2**). If the picture has a title, that is offered first. If it is known when the picture was taken, the day stands in front, so the order stays. The name only changes when you press **Rename**.
- Descriptions and answers can be wrong. Read them before you save them.

### Models in the internet

The viewer works with models on your own computer, and **no picture goes into the internet unless you allow it**: choose “Into the internet, too” at “The picture may go”, on the page of the AI assistant or of the AI image editor. Only one part of the program can go there, the plugin **Cloud services**. If you switch it off in **Settings → Plugins**, nothing can be sent at all.

- **OpenAI with a key:** enter the API key that you got there. Each picture costs money. It describes, answers, reads documents and changes a part of a picture.
- **Your ChatGPT plan** (Plus or Pro): choose **ChatGPT** in the list and press **Continue with ChatGPT**. The page of OpenAI opens in your browser, where you sign in and allow it; the program never sees your password. There are no further costs, what you ask counts for the limits of your plan. **Manage usage** shows how much is used, **Sign out** takes it back. The plan describes and answers, but it does not draw. OpenAI decides for which plans and countries it offers this.
- **Another service** that speaks like OpenAI: its address at “Another address”, beginning with `https://`, and the key.

Keys and the sign-in lie in the store of the system (KDE Wallet, Windows Credential Manager, macOS Keychain), not in a file. An orange cloud marks everything that would leave your computer, before it is sent.

### Documents and screenshots

With a document open, the menu **Image → AI** has the entry **Document: summary, question, table…**. It works with PDF, DjVu, Word and Excel files, e-books and text files.

- **Summary:** what matters in at most ten points, with the page numbers.
- **Question:** for example “What is the period of notice?”. If the document does not say it, it tells you so.
- **Facts as a table:** for example date, company and amount of an invoice. The table can be copied, or saved as a CSV file.

A long document is read part by part, which can take a while; you can also choose a single page. Scanned pages need the model for reading text, too. A model can be wrong: check what matters on the page it names.

**Explain the screenshot** says what it means that you see, for example an error message. If you select a part first, only that is looked at.

## Encrypt and hide

There are five things in **Tools → Encrypt and hide**. All of them run on your computer, and the original files are never deleted or overwritten.

- **Encrypt files…** Files or whole folders, with a password. Every file of a folder can be encrypted on its own (next to `photos` there is a folder `photos.age`, built the same way), or the whole folder becomes a single file (`photos.tar.gz.age`). The format is [age](https://age-encryption.org); other programs can open it, too.
- **Decrypt files…** opens such files and folders again.
- **Looking at encrypted pictures:** pictures that were encrypted one by one (`photo.jpg.age`) can be opened without decrypting them first, like all others: with a double click or by paging. With the first one the viewer asks for the password (a key file can be given, too) and tries it with the next ones by itself. The password and the decrypted picture are **only in the memory**, never on the disk, and gone when you close the program; **Forget the passwords of pictures** in the menu does that earlier. The strip of thumbnails shows only a padlock until the password fits; then the picture is there, with a small padlock in its upper right corner. The description, the camera data and the picture itself can be changed as usual: **Save** encrypts the file again with the same password, and nothing readable is ever written in its place. Only **Save as** makes a copy that is not encrypted, and the title of the dialog says so. Each picture takes about a second, because checking the password is slow on purpose. (When memory is short, the system may put a part of it into its own swap file; no program can prevent that. An encrypted disk protects against it. Of what you copy to the clipboard or print, the system may keep a copy, too.)
- **Hide files in pictures…** The file goes into one or more pictures, encrypted and unnoticed. Before anything is written you see which picture gets how much. Big PNG and WebP pictures take the most, JPEG less. If several pictures were needed, **all of them are needed** to get the file back.
- **Find hidden files…** Give the pictures or the folder and the password, and it finds the rest. It also finds what the tool `crypt-tool-stego` has hidden.
- **Look for hidden data…** Without a password it looks whether there is something in a file that no picture needs: an archive behind its end, an unknown part, or the traces of simple hiding programs in the lowest bits. It also shows single bits of the pixels as a picture. What this program hides in the pixels cannot be noticed this way.

![Encrypted pictures after the password: a small green padlock marks them](pictures/sealed-en.webp)

![Hiding a file in two pictures](pictures/hide-en.webp)

Beside or instead of the password you can choose a **key file**: any file, of which not a single byte may change. **With a forgotten password or a lost key file nobody can open the file.** The program does not save the password.

Copy a picture with something hidden only as a file. If a messenger or a picture editor saves it again, the hidden file is lost. Hiding it “behind the picture” gives more room, but whoever looks at how the file is built sees that there is something.

## Printing

![The print window](pictures/print-en.webp)

**Ctrl+P** opens a window with a preview of the paper. Choose there:

- **Size:** original size, as large as the paper, the whole paper filled, or your own size in centimetres or inches (type one side, the other one follows).
- **Position:** one of nine places on the paper. If the image fills the paper, the position decides which part is kept.
- **Margins**, paper, portrait or landscape, and the number of copies. The parts of the paper that the printer cannot reach stay free anyway.
- **Below the image:** the file name and the date (when the photo was taken, otherwise the date of the file).

**Print…** opens the print dialog of the system, where you choose the printer. **Quick print** uses the default printer at once.

## Batch processing

![Many pictures in one go](pictures/batch-en.webp)

**B** (or **File → Batch processing…**) changes many pictures in one go. Put files or folders into the list (or drop them there), choose what is to happen on the tabs, and press **Start…**. Before anything is written, the program says what it will do, and it can be stopped at any time. **The originals stay as they are**, unless you choose otherwise.

### What it can do

Tick the steps you need. They run from top to bottom; drag them to change the order.

| Step | What it does |
|---|---|
| **Fix the orientation** | turns the picture as the camera noted it; JPEG without loss |
| **Rotate / flip** | by 90, 180 or 270 degrees, horizontally, vertically; JPEG without loss |
| **Trim the edges** | cuts off edges of one colour, for example of scans, or black bars |
| **Crop to a shape** | to proportions such as 3:2 or 16:9, or to a size in pixels; you choose which part stays |
| **Resize** | width, height, a box or percent; **Only make smaller** leaves small pictures alone |
| **Reduce noise** | only as much as the picture has noise, edges stay |
| **Improve image** | light, contrast, haze and colours: **Natural**, **Wow** or **Dark photo** |
| **Automatic contrast / levels** | the darkest becomes black, the lightest white; “levels” also takes a colour cast away |
| **Light and colours** | brightness, contrast, gamma, saturation, hue, red, green, blue |
| **Grey, sepia, negative** | |
| **Blur**, **Sharpen** | sharpening is best after resizing |
| **Fill transparent areas** | with a colour |
| **Canvas size** | adds room around the picture, nothing is cut off |
| **Frame** | in a colour and a width |
| **Watermark** | the one you have saved in **Image → Watermark…** |

**Metadata:** keep it, remove only the position, or remove everything but the colour profile. The position also goes from XMP data and from videos and second pictures that are hidden in the file. Artist and copyright can be written into every file, and the date of the file can be set to the day the photo was taken.

### New names

**Rename the files** makes the new name from a pattern. The list shows every new name at once, and marks in red what does not work.

| In the pattern | Becomes |
|---|---|
| `$F`, `$E` | the old name, the ending |
| `$Y`, `$y`, `$M`, `$D` | year (2026, 26), month, day |
| `$H`, `$m`, `$S` | hour, minute, second |
| `$w`, `$h` | width, height |
| `###` | a counter, as many digits as there are signs; its start and its step can be chosen |
| `$$` | the sign $ |

`$Y-$M-$D_###` makes `2026-07-14_001.jpg`. The date is that of the photo, otherwise that of the file. A text in the old names can be replaced, too.

### Where the new files go

Into a folder `exo-batch` beside each picture, into a folder of your choice, or in place of the originals. You can also convert them (into JPEG, PNG, WebP, BMP or TIFF), set the quality and note the resolution for printing (DPI). If a name is taken, the program asks, adds a number, skips the file or overwrites it. A picture of the list is never overwritten by another one.

### Recipes

**Save as…** keeps all settings of the window under a name. Choose it from the list the next time, or use it from the command line:

```
exoimageviewer --no-gui --batch-recipe "For the web 1920" ~/Pictures/holiday
```

## Screenshots

![The settings of the screenshots](pictures/screenshot-en.webp)

**Tools → Screenshot** takes all monitors, one monitor, the active window (with or without its frame), an area or a fixed rectangle. In **Settings → Screenshot** you choose what happens then: show it here, copy it, save it. The file type is PNG, JPEG or WebP. The mouse pointer can be on the picture, and the program can wait some seconds first (switch it on in the menu). On Linux "Taken by" sets who takes the picture: the program itself through KWin (KDE), Spectacle, the portal of the desktop, or a program of your choice.

**Standing by next to the clock:** the window goes away and an icon stays next to the clock. Every press of the keys (**Ctrl+Print** unless changed) saves a picture. In **Settings → Stand-by** every kind of screenshot can have its own keys. This needs "Save it to a file", a folder and a file name. A click on the icon brings the window back and ends the stand-by.

**Fixed rectangle:** always the same part of the screen. Take all monitors, select the part with the right mouse button, then press **Settings → Screenshot → From the selection**.

**Timed series…** takes a picture every few seconds. With keys in **Settings → Stand-by**, one press starts the series and the next one stops it.

## Files, other programs, small helpers

- **Favourite folders:** ten folders in **Settings → Favourite folders**. **Ctrl+1 … Ctrl+0** copies the picture there, **Alt+1 … Alt+0** moves it. So a whole folder is sorted with the keyboard alone.
- **Rename (F2)**, **Move to trash (Delete)**. Nothing is deleted without the trash.
- **Open with** and **Edit in another program (Ctrl+E):** the list is in **Settings → Programs**, for each program the file types it is for. If the other program changes the picture, it is read again by itself.
- **Clipboard:** **Ctrl+C** copies the picture or the selected part. **Ctrl+V** shows a picture from the clipboard; then it can be changed and saved.
- **Color picker** (menu **Tools**): shows the colour below the mouse; a click holds it, so that you can copy it.
- **Set as wallpaper** (menu **Image**): filled, fitted, stretched, centred or tiled.
- **Show on map**, **Copy GPS position** (menu **Image**): for photos that know where they were taken. The map opens in your browser.
- **Open folder in image browser (Ctrl+Shift+B):** jumps to the same picture in [ExoImageBrowser](https://github.com/JoeSz/ExoImageBrowser), or opens the folder in another program of your choice.

## The settings, page by page

![The settings](pictures/general-en.webp)

**Ctrl+,** opens them. What you choose counts from **OK** on; only a skin and its colours are shown at once. The search field at the upper left finds a page or a single setting by its name.

| Page | What you find there |
|---|---|
| **General** | language, order of the pictures, what the mouse wheel does, memory for loading ahead, the image browser, start again after the last picture, **Esc** quits, size of the letters, the icon beside the clock, several windows at once |
| **View** | whether the window follows the picture, the colour around it, transparent areas, exact colours, width of the magnifier, which bars are seen, what is written on the picture, the database of photo-describe |
| **Appearance** | light, dark or as the system, the look of buttons and lists, see-through menus, the skin |
| **Toolbar** | which buttons are seen and in what order, buttons of your own |
| **File types** | which types are shown when paging, further endings, the quick run through videos |
| **Programs** | the programs for **Open with** and **Ctrl+E**, each with its file types |
| **Saving** | quality of JPEG and WebP, compression of PNG, whether **Save as** asks for them |
| **Screenshot** | who takes it, what happens then, mouse pointer, waiting time, file type, folder and name, the fixed rectangle, the folder of the series |
| **Stand-by** | the keys for each kind of screenshot |
| **Favourite folders** | the ten folders for **Ctrl** and **Alt** with a number |
| **System** | start menu and “Open with”, and in which file the settings are |
| **Plugins** | switches them on and off; below it every plugin that has something to set has a page of its own. Those of the AI say where they work: "(local)", or "(internet)" when you have chosen a model there |
| **Storage** | where the settings and the data of the program are |
| **Status** | what the program uses from the system, whether it is there, and how to get it |

**The icon beside the clock** is off at first. Switch it on in **Settings → General**, and the program stays there when you close its window: the next picture opens faster. There is always one window then, and a new picture opens in it. A click on the icon brings the window back, **Quit** in its menu or **Ctrl+Q** ends the program. When the window is closed, the passwords of encrypted pictures are forgotten. The icon can be drawn in one colour that fits to the taskbar, always light, always dark, or coloured. Some desktops (GNOME) need an extension for such icons; without it the program ends with its window.

Without the icon, **Several windows at once** decides: on, every start opens a window of its own; off, a new picture opens in the window that is there.

**Where the program keeps its things:** in two folders, which you choose in **Settings → Storage**: one for the settings (with own icons, plugins and skins), one for the data (loaded models, Ollama, mpv). Each can be beside the program in `exo-data`, in your own folder for programs, or in any other one. If you change a place, the program asks whether what is there shall come along, and makes the change at its next start. The old files stay until you delete them on that page.

- **From an older version** everything comes along by itself at the first start. Close all windows of the old version before it. If one is open, everything stays at the old place, and the move is made at the next start.
- **After that an older version** does not find the models any more, and it has the settings of before.
- **Models in a common folder** (`~/.ai`) are not touched, and ComfyUI always stays where it is: it does not run any more after a move.

![Choosing the buttons of the toolbar](pictures/toolbar-en.webp)

![The plugins](pictures/plugins-en.webp)

## Command line

`exoimageviewer FILE` opens a picture, `exoimageviewer FOLDER` the first picture of a folder.

| Command | What it does |
|---|---|
| `exoimageviewer --screenshot all` | screenshot of all monitors, shown in the window |
| `exoimageviewer --screenshot window --no-gui -o shot.png` | saves the active window without opening a window |
| `exoimageviewer --screenshot rect --rect 0,0,800,600 --pointer` | a fixed rectangle, with the mouse pointer |
| `exoimageviewer --screenshot all --series` | one more numbered picture in the folder of the day |
| `exoimageviewer --standby` | starts next to the clock |
| `exoimageviewer --no-gui --batch *.jpg --batch-resize 1920 --output-dir small` | makes pictures smaller |
| `exoimageviewer --help` | all switches |

### Screenshots from the command line

| Switch | What it does |
|---|---|
| `--screenshot MODE` | `all` monitors, `monitor`, `window`, `content` (the window without its frame), `region` or `rect` |
| `--rect X,Y,WIDTH,HEIGHT` | the rectangle for `rect`; otherwise the one from the settings |
| `--delay SECONDS` | waits first |
| `--pointer` | the mouse pointer is on the picture |
| `--no-gui`, `-o FILE` | saves without a window: `.png`, `.jpg` or `.webp` |
| `--series` | the next number in the folder of the series; good for a shortcut of the desktop |
| `--interval SECONDS`, `--count N` | with `--series`: a picture every so many seconds, so many times |

### Batch processing from the command line

Always with `--no-gui`. **Try it with `--dry-run` first:** it only shows what would be written.

| Switch | What it does |
|---|---|
| `--batch FILE FOLDER …` | these pictures, and all in these folders |
| `--batch-recipe NAME FILE FOLDER …` | with a recipe that you have saved; further switches go before it |
| `--batch-recursive` | the folders inside, too |
| `--batch-fix-orientation` | turns the pictures as the camera noted it |
| `--batch-rotate 90`, `180`, `270`, `flip-h`, `flip-v` | rotates or flips |
| `--batch-resize SIZE` | `1920` (width), `x1080` (height), `1920x1080` (fits into it), `50%` |
| `--batch-only-shrink`, `--batch-stretch` | never larger; exactly this size, even if it distorts |
| `--batch-enhance natural`, `wow`, `dark` | improves the picture; `--batch-enhance-strength 80` in percent |
| `--batch-watermark` | the saved watermark |
| `--batch-format FORMAT` | converts into `jpg`, `png`, `webp`, `bmp` or `tiff` |
| `--batch-quality 90`, `--batch-webp-lossless`, `--batch-png fast`, `default`, `best` | how it is saved |
| `--batch-remove-gps`, `--batch-remove-metadata` | removes the position, or all data but the colour profile |
| `--batch-artist NAME`, `--batch-copyright TEXT` | writes them into the files |
| `--batch-file-time` | the file gets the date of the photo |
| `--batch-name 'PATTERN'` | new names, see [New names](#new-names); in single quotes because of the `$` |
| `--batch-counter-start N`, `--batch-counter-step N` | for `###` |
| `--batch-file-date` | the dates in the name are those of the file |
| `--batch-replace FROM TO` | replaces a text in the names |
| `--output-dir FOLDER` | where the new files go; otherwise `exo-batch` beside each picture |
| `--overwrite-originals`, `--trash-originals` | replaces the originals, or puts them into the trash after the new file is there |
| `--on-conflict stop`, `number`, `skip`, `overwrite` | when a name is taken |
| `--dry-run` | only shows what would be written |

```
exoimageviewer --no-gui --batch ~/Pictures/holiday --batch-recursive --batch-resize 1920x1080 --batch-only-shrink \
  --batch-format webp --batch-remove-gps --batch-name '$Y-$M-$D_###' --output-dir ~/web --dry-run
```

`--integrate` and `--remove-integration` (Linux) put the program into the start menu and take it out again.

## Questions and answers

### Which files can it open?

JPEG, PNG, WebP, GIF, BMP, TIFF, ICO, HEIC (the photos of iPhones), AVIF, JPEG XL, SVG, PSD and PSB (Photoshop), KRA (Krita), ORA (OpenRaster), XCF (GIMP), PDF, DjVu and the RAW files named above. TGA, QOI, PNM, DDS, OpenEXR and Radiance HDR as well. A JPEG may be called `.jpg`, `.jpeg`, `.jpe` or `.jfif`, and a picture without an extension is recognised, too. It saves JPEG, PNG, WebP, BMP, TIFF and ICO. An ICO file gets several sizes, from 16 to at most 256 pixels. HEIC and AVIF are only opened: a changed picture is saved in one of the other formats, and **Batch processing (B)** turns a whole folder of iPhone photos into JPEG files (choose JPEG as the format there).

**Files with layers** (Photoshop, Krita, OpenRaster, GIMP) are shown as the finished picture, the layers themselves cannot be changed here. A plugin that comes with the program reads them: **Photoshop, Krita, GIMP** in **Settings → Plugins**. Photoshop and Krita save the finished picture beside the layers; if somebody has switched that off ("Maximize compatibility" in Photoshop), the file cannot be shown. GIMP does not save it, so the viewer puts the layers together itself: opacity, masks, groups and the layer modes. Two things are missing: the filters that GIMP 3 keeps beside a layer, and the mode "Colour erase".

### Are the colours right?

A picture can carry a **colour profile**: it says what its numbers mean. Cameras set to Adobe RGB and phones (Display P3) use other ones than the usual sRGB, and a program that ignores this shows such pictures a little pale. The viewer reads the profile of the picture, and also the sign that many cameras write into the EXIF data instead of a profile.

- **On the screen** the colours are turned into those of your monitor: on Windows with the profile chosen in the colour management of Windows, on Linux with X11 with the one that the desktop has set. With Wayland the desktop does the part of the monitor itself. On macOS the profile of the monitor is not used yet.
- **The picture itself does not change.** Edited and saved as JPEG, PNG, WebP or TIFF it keeps its profile and all its colours. BMP and ICO cannot hold a profile, there the colours become sRGB; so do a printed picture, one on the clipboard and the wallpaper.
- The sidebar shows the name of the profile under **Colour profile** if it is not sRGB.
- **Settings → View → Exact colours** switches it off, for comparing.

### What are plugins?

Additional functions, in **Tools → Plugins**, or further kinds of files. The video player, the AI image tools and the plugin for PDF and DjVu come with the program and are switched on. **Text documents** can be loaded with a button on the page "Manage", and removed there; the loaded file goes into the folder `plugins/text-documents/downloaded`. Others are made by other people: such a plugin is a folder that you put into the folder shown in **Settings → Plugins**; there you also switch it on. It can do everything that any other program can, so switch on only what you trust. How to write one: [plugins.md](https://github.com/JoeSz/ExoImageViewer/blob/main/docs/plugins.md).

### Can it have other colours and icons?

![Four of the seventeen skins](pictures/skins-en.webp)

Yes: **Settings → Appearance**. Seventeen skins come with the program. **Midnight** (dark), **Paper** (light) and **High contrast** change the colours, **Line icons** the icons, and the other eleven (Breeze, Fluent, Garuda, Solar, Suite, Pastel, FM Color, Plump, Flat Color, Poly, Ultimate) both, with pastel colours. **Szalon** is the look of the image browser (ExoImageBrowser). A click shows one at once, but it is only kept with **OK**. You can also make your own: a skin is a folder or a zip file with a text file for the colours and, if you like, SVG icons; there is no program in it. A zip file need not be unpacked, just put it into the folder that **Open folder** shows. How to make one: [skins.md](https://github.com/JoeSz/ExoImageViewer/blob/main/docs/skins.md). On Windows and on a Mac the text fields keep the light or dark colours of the system.

**You can change every colour of a skin yourself**, at any time: **Settings → Appearance → Colours of this skin**. Click a colour and choose another one, or type it as `#c58be6`. All windows show it at once, and it is kept with **OK**. Every skin keeps its own changes, for the light and for the dark look, and a button beside it takes them away again. The files of the skin are not touched.

**The icons** can be those of another skin: **Settings → Appearance → Icons**. The colours stay those of the chosen skin.

### What is really in a file?

![The bytes of a photo, its parts in colour](pictures/hex-en.webp)

**Tools → Bytes of the file (HEX)…** (**Ctrl+Shift+H**) shows every byte of the picture that is open, and follows you to the next one. The parts have colours: EXIF, title and tags, colour profile, small preview, picture data, and what stands behind the end of the picture (for example the film of a motion photo). Click a part in the list to go there. You can search for text or for bytes (`FF D8`), go to an address, and select with the mouse and copy.

**Change bytes:** with this on you can also type into the file, in the column of the bytes or in that of the text (**Tab** goes from one to the other). With **Type over** the size of the file stays the same and **Delete** writes zeros; with **Put in between** (the **Insert** key) typed bytes go between the others and **Delete** takes out what is chosen. What was changed has a red line below it. **Ctrl+Z** and **Ctrl+Y** undo and redo, **Ctrl+V** pastes. A double click on a part in the list chooses all of it, so what stands behind the end of a picture is easily taken out. The file is only touched after **Save…**, and the program asks first whether to overwrite it or to make a new one. Wrong bytes can ruin a picture, so a new file is the safer way.

### Does it send anything to the internet?

No, not by itself. Three things use the network, and only when you press their button: the map of a photo (OpenStreetMap), looking for and loading a newer version (GitHub), and loading the AI models (Hugging Face, Python Package Index). Your pictures do not leave your computer. There is one possible exception, and only if you allow it: “The picture may go” in the settings of the AI assistant is limited to this computer at first, but you can allow your own network or the internet.

### It does not start on Linux

A downloaded file must first be allowed to run: `chmod +x FILE`, or in its properties in the file manager. The normal program needs Qt 6.8 or newer and fontconfig from the system. If something is missing, a window names it and shows the command that installs it. The AppImage has these libraries inside.

### Normal program or AppImage?

The normal program is two files in one folder: `exoimageviewer`, which you start, and `exoimageviewer.app` beside it. It starts faster, needs less memory and uses the Qt 6 of the system. The AppImage is one single file. The AppImage brings Qt and the Breeze look of KDE with it, for systems without Qt 6. **Settings → Look of buttons and lists** changes the look.

### How do I get a newer version?

**Help → About → Look for a newer version**, then **Update now**. The new file is loaded from GitHub, checked and started once for a test. Only then does it replace the old one. If anything goes wrong, the old version stays. On a Mac, and where the folder is write-protected, there is only a link to the download page.

### Where are the settings?

Usually beside the program, in `exo-data/viewer/settings`. If nothing can be written there, in your own folder: `~/.config/exo/viewer` on Linux, `%APPDATA%\exo\viewer` on Windows. The file is called `settings-linux.toml` or `settings-windows.toml`. You see and change the place in **Settings → Storage**.

### How much memory does it use?

An open picture lies unpacked in the memory, so it needs far more than its file. The two next and the two previous pictures are loaded ahead. When memory is short, nothing is loaded ahead. The limit is in the settings.
