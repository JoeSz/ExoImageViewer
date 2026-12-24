# Saját ikonok

Az ExoImageViewerhez rajzolt ikonok, Papirus-stílusban (22×22-es műveleti ikonok, benne 16 pixeles rajz,
`ColorScheme-Text` színnel, mint a Papirus `22x22/actions`; a programikon 64×64). Licenc: GPL-3.0-or-later, mint a program.

| Fájl | Mire |
|---|---|
| `exoimageviewer.svg` | a program ikonja (kereső-sarkok egy fotó körül) |
| `joeszalai.svg` | Joe Szalai logója, a Névjegy rajzolja ki (`src/app/about.rs`) |
| `screenshot-all-monitors.svg` | képernyőkép az összes monitorról |
| `open-picture.svg` | az üres ablak kezdőképernyője (kép, benne nyíl) |
| `exoimageviewer.ico` | a programikon Windowsra (16-256 px, az SVG-ből `rsvg-convert`-tel), az exe-be fordítva |
| `exoimageviewer.png` | a 256 pixeles kép az `.ico` fájlból, az AppImage ikonja |
| `exoimageviewer.rc` | a Windows-erőforrásfájl, amely az ikont az exe-be teszi (`build.rs`, `windres`) |
