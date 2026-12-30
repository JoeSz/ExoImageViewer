# Making a skin

English · [Magyar](skins.hu.md) · [Deutsch](skins.de.md)

A skin changes the colours and the icons of the program. It is a folder with a file `skin.toml` and, if you like, a folder `icons`. There is no
program in it, only colours and pictures. ExoImageViewer, ExoImageBrowser and ExoMotion read the same format, so one skin works in all three.

![Four of the seventeen skins](guide/pictures/skins-en.webp)

The program looks for such folders in `skins` beside its settings file (**Settings → Appearance → Open folder**) and in `skins` beside the program. If both
have a folder of the same name, the one beside the settings file is taken. The skin is chosen in **Settings → Appearance**.

```
skins/
  midnight/
    skin.toml
    icons/
      document-open.svg
      zoom-in.svg
```

### Or one zip file

`skins/midnight.zip` works like the folder `skins/midnight`: put `skin.toml` and `icons` into a zip file and give away that one file. Nobody has to
unpack it, the program reads it as it is and writes nothing to the disk. The files may be at the top of the zip or all inside one folder.
If there is a folder of the same name beside it, the folder is taken. So while you make a skin, or to change one, work in the folder.
A zip file may have up to 64 MB, and none with a password.

## skin.toml

```toml
api = 1
name = "Midnight"
names = { hu = "Éjkék", de = "Nachtblau" }   # the name in other languages

[dark]                    # with a dark system; [light] with a light one
window = "#141a26"        # the background of the windows
text   = "#e6ebf5"
field  = "#0e131c"        # lists and text fields
button = "#1f2838"        # buttons and raised areas
accent = "#4c8dff"        # what is chosen, links
border = "#2b3547"
canvas = "#0a0e15"        # around the picture or the video

[icons]
one-color = true          # all icons of the skin are drawn in the colour of the text
```

- **Everything but `api` and `name` can be left out.** A colour or an icon that is missing stays as it is without a skin.
- With `[light]` and `[dark]` the program follows its setting "Colours of the program". With only one of them it always has that one.
- With neither of them the skin only changes icons.
- A pale `accent` is no problem: where it is the colour of a text, the program makes it darker (or lighter) until it can be read.
- Colours are written `#rrggbb`. The text on `accent` is black or white, whichever can be read better.
- If the user has chosen a colour of their own around the image, that one is used and not `canvas`.
- The user can change every colour in the settings, for the light and for the dark look. That is kept in the settings of the program,
  `[own-colors."midnight".dark]` with the same names as here, and never written into the skin.
- A key that the program does not know is ignored. A skin with an `api` that is too new is not used, and the settings say so.

On Linux the buttons, fields and menus take the colours of the skin, too. On Windows and macOS they keep the light or dark colours of the system, and
everything else takes those of the skin.

## Icons

Every icon is an SVG file of its own in `icons`, at most 1 MB. **The name of the file decides which icon it replaces.** A file that is missing or
damaged is no problem: the program takes its own icon.

**The icons of a Linux icon set (Papirus, Breeze, Adwaita …) can be copied as they are**, the program knows their usual names:

- Copy the files themselves, without folders. The sets have a folder for each size; 22 or 24 is right: `cp -L /usr/share/icons/Papirus/22x22/actions/*.svg icons/`,
  the folders and drives are in `places` and `devices`. `-L` copies the pictures and not the links that many of them are.
- Files that the program does not know do no harm.
- If the icons of the set are all grey, write `one-color = true`, or they can hardly be seen on dark windows.
- A name may end in `-symbolic`, as with GNOME. If there are both, the one without it is taken.
- Mind the licence of the set if you pass the skin on, and put its name and licence into a file `LICENSE.txt` beside `skin.toml`.

The icons are shown between 16 and 48 pixels, so draw them on a square of 24 or 32 and leave out small details.

With `one-color = true` only the form of the icons counts: they are drawn in the colour of the text, light on dark and dark on light. The icons of the
program itself, which are taken where the skin has none, keep their colours.

The icons of ExoImageViewer:

| File (without `.svg`) | Where | Also taken |
|---|---|---|
| `batch` | batch processing | |
| `color-picker` | color picker | `color-select` |
| `document-edit` | edit in another program; change a text | |
| `document-open` | open | |
| `document-print` | print | |
| `document-save` | save | |
| `document-save-as` | save as | |
| `draw-area` | drawing: remove a part | `select-rectangular` |
| `draw-arrow` | drawing: arrow | |
| `draw-bubble` | drawing: speech bubble | `edit-comment` |
| `draw-ellipse` | drawing: ellipse | |
| `draw-eraser` | drawing: eraser | |
| `draw-fill` | drawing: fill | `fill-color`, `color-fill` |
| `draw-line` | drawing: line | |
| `draw-marker` | drawing: marker | `draw-highlight` |
| `draw-number` | drawing: number | |
| `draw-pen` | drawing: pen | `draw-freehand` |
| `draw-picture` | drawing: put in a picture | `insert-image` |
| `draw-rect` | drawing: rectangle | `draw-rectangle` |
| `draw-redact` | drawing: solid bar | |
| `draw-select` | drawing: choose and move | `tool-pointer`, `cursor-arrow` |
| `draw-text` | drawing: text | `insert-text` |
| `drive` | a drive in the folder tree | `drive-harddisk` |
| `edit-delete` | remove | |
| `edit-redo` | redo | |
| `edit-undo` | undo | |
| `folder` | a folder in the folder tree | |
| `folder-favorite` | a favourite folder | `folder-favorites`, `folder-bookmark` |
| `folder-home` | the home folder | `user-home`, `go-home` |
| `folder-pictures` | the folder of pictures | |
| `folder-tree` | show the folder tree | `view-list-tree`, `view-sidetree` |
| `go-next` | next image | |
| `go-previous` | previous image | |
| `image-draw` | draw on the image | `draw-brush` |
| `magnifier` | magnifier | `edit-find` |
| `state-no` | something is missing (a red cross) | |
| `object-flip-horizontal` | flip horizontally | |
| `object-flip-vertical` | flip vertically | |
| `object-rotate-left` | rotate left | |
| `object-rotate-right` | rotate right | |
| `only-picture` | only the picture, without bars | `image-x-generic` |
| `open-picture` | the large picture of the start page | |
| `pencil` | change a button of your own | `edit-rename` |
| `place-here` | AI: on this computer (green) | |
| `place-internet` | AI: in the internet (orange) | |
| `place-network` | AI: in your own network (blue) | |
| `program` | a button of your own without a picture | `application-x-executable`, `system-run` |
| `screenshot-all-monitors` | screenshot | `applets-screenshooter`, `camera-photo` |
| `select-shape` | form of the selection | `edit-select-lasso` |
| `settings` | settings | `settings-configure`, `configure`, `preferences-system` |
| `show-menubar` | show the menu bar | `application-menu`, `show-menu`, `open-menu` |
| `sidebar` | sidebar | `sidebar-show-right`, `view-right-pane` |
| `thumbnail-strip` | thumbnail strip | `view-preview` |
| `transform-crop` | crop | `image-crop` |
| `transform-rotate` | fine rotation | |
| `transform-scale` | resize | `image-resize` |
| `view-compare` | compare two images | `view-split-left-right`, `view-dual` |
| `view-fullscreen` | full screen | |
| `view-refresh` | refresh | |
| `state-yes` | something is there (a green tick) | |
| `zoom-fit-best` | fit to window | |
| `zoom-fit-width` | fit width | |
| `zoom-in` | zoom in | |
| `zoom-original` | actual size | |
| `zoom-out` | zoom out | |

ExoImageBrowser and ExoMotion also have these (and share many of those above: `folder`, `settings`, `edit-undo`, `document-open` …):

| File (without `.svg`) | Where | Program | Usual other names |
|---|---|---|---|
| `edit-find` | search | browser | `system-search`, `search` |
| `folder-new` | new folder | browser | `folder-add` |
| `folder-subfolders` | with the folders inside | browser | `view-list-tree`, `folder-open` |
| `go-up` | one folder up | browser | |
| `journal` | journal: what was done | browser | `view-history`, `document-open-recent` |
| `list-add` | add | motion | `add` |
| `marked` | only the marked ones | browser | `emblem-favorite`, `bookmark-new`, `bookmarks` |
| `quick-sort` | quick sorting | browser | `view-task`, `mail-move`, `document-send` |
| `rating` | a star of the rating | browser | `starred`, `emblem-favorite`, `rating-full` |
| `rating-empty` | a star that is not given | browser | `non-starred`, `rating-unrated` |
| `similar-pictures` | pictures that are alike | browser | `edit-copy`, `edit-duplicate` |
| `theme-dark` | dark colours | browser | `weather-clear-night` |
| `theme-light` | light colours | browser | `weather-clear` |
| `view-columns` | pictures in columns | browser | `view-column`, `view-dual`, `view-split-left-right` |
| `view-grid` | pictures of the same size | browser | `view-list-icons`, `view-app-grid` |
| `view-list` | list | browser | `view-list-details`, `view-list-text` |
| `view-more` | menu | browser | `overflow-menu`, `view-more-horizontal`, `open-menu` |
| `view-panes` | two panes | browser | `view-split-left-right`, `view-dual` |
| `view-rows` | pictures in rows | browser | `view-list-compact`, `view-split-top-bottom` |
| `view-sort` | order | browser | `view-sort-ascending`, `view-sort-descending` |
| `window-close` | close, take away | both | `dialog-close`, `gtk-close` |
| `audio-volume-high` | sound | motion | |
| `audio-volume-muted` | muted | motion | |
| `audio-x-generic` | a file without a picture | motion | `folder-music` |
| `media-playback-pause` | pause | motion | |
| `media-playback-start` | play | motion | |
| `media-playback-stop` | stop | motion | |
| `media-playlist-repeat` | repeat all | motion | |
| `media-playlist-repeat-song` | repeat one | motion | `media-playlist-repeat-one`, `media-repeat-single` |
| `media-playlist-shuffle` | shuffle | motion | |
| `media-record` | record | motion | |
| `media-seek-backward` | back a little | motion | |
| `media-seek-forward` | forward a little | motion | |
| `media-skip-backward` | previous file | motion | |
| `media-skip-forward` | next file | motion | |
| `view-media-playlist` | the list of files | motion | `playlist`, `media-playlist-append`, `amarok_playlist` |

`place-here`, `place-network`, `place-internet`, `state-yes` and `state-no` say something with their colour, so a skin with `one-color = true` should leave them out.
The logo of the program is not replaced.

## Trying it

1. **Settings → Appearance → Open folder**, and make a folder with a name of its own there. (An update replaces the skins that came with the program,
   so change a copy of them.)
2. **Check again** reads the list and the chosen skin anew, also after you have changed a file.
3. If something is wrong in `skin.toml`, the reason stands below the list.
