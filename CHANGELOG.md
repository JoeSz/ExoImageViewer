# Changes

The newest version is on top. What a function does in detail: [user guide](docs/guide/en.md).

## 0.50.0

- **Settings → Storage:** you choose where the settings and where the data of the program (models, Ollama, mpv) are: beside the program in `exo-data`, in your own folder, or anywhere else. What is there comes along by itself at the first start of this version.
- **Close all windows of an older version before the first start.** An older version does not find the models any more after it.
- Settings: only plugins with something to set have a page of their own. The others are switched on and off in the list of **Plugins**.
- The pages of the AI plugins say where they work: "AI assistant (local) v1.1.0", or "(internet)" when a model there is chosen.
- An **example plugin** lies among the others, switched off, for those who want to write one of their own.
- Windows: the program and every plugin say in the properties of the file what they are (name, version, licence), and that they need no special rights.
- For developers: [building the program step by step](docs/developer/building.en.md) and [the source code](docs/developer/code.en.md), in three languages.
- The thumbnail strip slides in and out like the panels at the sides.
- The letters of the status bar are smaller.
- Repaired: during the quick silent run through a video its line jumped to and fro.
- Repaired: a video whose picture came late or could not be unpacked was said to have no picture. The viewer waits longer now and names the format.
- Repaired: the AppImage opened no window on systems with a newer Qt than its own (Arch, Garuda).
- Repaired: on Windows the names of the menus had a "&" in them. Alt and the underlined letter opens a menu there, too.
- Repaired: on Linux the text of the button on the start page could hardly be read under the mouse.
- Repaired: the button "Get mpv…" covered the message above it.
- Windows: a long menu may hang out of the window. All systems: an entry keeps its colour while its inner menu is open.

## 0.49.0

- **An icon beside the clock**, off at first (**Settings → General**). With it the program stays there when its window is closed, and the next picture opens faster, always in the same window. The icon is drawn in one colour that fits to the taskbar, or light, dark or coloured.
- Without the icon "Several windows at once" decides whether a new start opens a window of its own. It counts at once now, not from the next start.
- **The size of the letters** can be chosen (10 to 24), for the texts, buttons, fields and menus of all windows.
- The menus have icons, a soft shadow and the keys in a column of their own, the same as in the other Exo programs. "Move to trash" is the last entry of its menu, in red.
- Short messages ("Colour copied") stand at the lower edge of the window for some seconds, also without the status bar.
- The settings lie beside the program. Only if there are none, but some in the folder of the user, those are used; they are no longer copied.

## 0.48.1

- Linux: a button installs mpv when it is missing for videos. The system asks for the password; the command can also be copied.
- Fedora: a video in a format that Fedora leaves out (HEVC of many phones) says so, and a button adds the formats.
- Repaired: under Wayland the window could stop showing changes (folder tree, "Only the picture", thumbnails …) until another picture was opened.
- Repaired: under Linux the mouse wheel turned several pictures at once. Now one notch is one picture, also with wheels that report finer steps.

## 0.48.0

- The description card also shows what other programs have written into the picture: title and description in a second language, the names of the place, and whether the picture is one of a series.
- Switched on in the settings (**View → Sidebar**), the sidebar adds what only the database of the script photo-describe knows, for example the text in the picture. What stands in the picture itself always comes first.
- Repaired: on Windows the settings window did not have the colours of the skin.

## 0.47.0

- Colours are right for pictures in Adobe RGB, Display P3 and other colour profiles, and on a monitor with a profile of its own. Edited and saved, such pictures keep all their colours.
- Pictures of Krita (`.kra`), OpenRaster (`.ora`) and GIMP (`.xcf`). Together with those of Photoshop they are read by a plugin of their own.
- A new settings window, the same as in the other Exo programs: a search field, one line for each thing, a short explanation where it helps.
- Every colour of a skin can be changed by hand, for the light and for the dark look. The icons can be those of another skin.
- Linux: if the program cannot start because the system is older than it, the window says what helps.
- Ubuntu, Debian: if Qt is missing, the window shows the command that installs it, as on the other systems.
- The user guide in the program is complete now, and there is one for developers, both in three languages.

## 0.46.0

- Encrypted pictures can be changed: description, camera data and the picture itself. **Save** encrypts them again with the same password.
- The thumbnail strip shows encrypted pictures with a small green padlock, once the password fits.
- ExoImageBrowser hands over passwords that were entered there already.

## 0.45.0

- Pictures encrypted with a password (`photo.jpg.age`) are shown like all others, decrypted only in the memory.

## 0.44.0

- One button sets up Ollama with a model that understands pictures.
- Repaired: setting up ComfyUI on Windows stopped at the first step.

## 0.43.0

- Models in the internet are a plugin of their own (**Cloud services**), which can be switched off. New: signing in with ChatGPT and using that plan.

## 0.42.0

- One common folder for the models of all AI programs. ComfyUI that already runs gets only the missing model.

## 0.41.0

- One button sets up ComfyUI with a model that draws. The program with the model can be started from the viewer. Automatic1111 and Forge.

## 0.39.0, 0.40.0

- **Change a part:** draws something else into a painted part of the picture, with Lemonade, stable-diffusion.cpp or ComfyUI.

## 0.38.0

- Summaries, questions and tables from documents; explained screenshots.

## 0.35.0 to 0.37.0

- Encrypting files and folders, hiding files in pictures, looking for hidden data.
- **Select the subject** with AI; a selection can be corrected by hand.

## 0.32.0 to 0.34.0

- Skins: other colours and icons, sixteen of them come with the program.
- The bytes of a file can be changed (HEX editor). Selective focus.

## 0.29.0 to 0.31.0

- Selecting with an ellipse or by freehand. Automatic red-eye removal. Plugins talk in JSON.

## 0.26.0 to 0.28.1

- AI assistant: title, description and tags from a language model on this computer, questions about a picture, translations, names for files.
- Changing the camera data (EXIF).
- **Ctrl+Shift+B** jumps to the same picture in ExoImageBrowser.

## 0.22.0 to 0.25.0

- Settings with a page for every subject and every plugin, buttons of your own on the toolbar.
- Word, Excel, PowerPoint, e-books and texts. Folder tree. Bent pages are made flat.

## 0.16.0 to 0.21.1

- AI on this computer: enlarging, removing the background, objects and noise, reading text.
- Speech bubbles, **Only the picture**, mpv for Windows with one button.

## 0.15.0

- The video player is a plugin.
