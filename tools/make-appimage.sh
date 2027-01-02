#!/usr/bin/env bash
# Packs the built Linux program with the libraries it needs into one file that runs without installing anything:
#   exoimageviewer-VERSION-linux-x86_64.AppImage  and  SHA256SUMS.txt
#
# Usage: APPIMAGETOOL=/path/to/appimagetool-x86_64.AppImage make-appimage.sh [OUTPUT_FOLDER]
# Run it in the project folder after `cargo build --release` (Qt 6 with its Svg and Wayland parts; Breeze, if installed,
# comes along). The releases are built on Debian 13 (.github/workflows/build.yml): what is built on an older system also
# runs on newer ones, not the other way round. Debian: QT_PLUGINS=/usr/lib/x86_64-linux-gnu/qt6/plugins
# appimagetool: https://github.com/AppImage/appimagetool/releases (it fetches the start part of AppImages itself).
#
# The Qt plugins look for libraries three folders above their own (qt6/plugins/KIND), so they lie as in the system.
# How the program finds its libraries: it lies in the same folder as they do (build.rs: $ORIGIN) and is loaded from there
# by the starter in usr/bin; qt.conf names the Qt plugins. So no LD_LIBRARY_PATH is needed: the system's own programs started from here (print dialog, editors, web
# browser) keep the libraries of the system.

set -euo pipefail

BUILT="${CARGO_TARGET_DIR:-target}/release"
STARTER="$BUILT/exoimageviewer"
PROGRAM="$BUILT/libexoimageviewer_app.so"
OUTPUT="${1:-dist/linux}"
APPIMAGETOOL="${APPIMAGETOOL:-appimagetool}"
QT_PLUGINS="${QT_PLUGINS:-/usr/lib/qt6/plugins}"

# Left to the system: every desktop has them, and they have to fit its kernel, graphics driver or font settings
# (after the list of the AppImage project, github.com/AppImage/pkg2appimage/blob/master/excludelist).
SYSTEM_LIBRARIES='^(ld-linux.*|libc|libm|libdl|librt|libpthread|libresolv|libutil|libGL|libEGL|libGLX|libGLdispatch|libOpenGL|libdrm|libgbm|libvulkan|libX11|libX11-xcb|libxcb|libwayland-client|libfontconfig|libfreetype|libharfbuzz|libexpat|libz)\.so'

# Without the ones for OpenGL and embedded screens: the program draws by itself.
PLUGINS=(
    platforms/libqxcb.so
    platforms/libqwayland.so
    # (its name before Qt 6.10)
    platforms/libqwayland-generic.so
    platforms/libqoffscreen.so
    platformthemes/libqxdgdesktopportal.so
    platforminputcontexts/libcomposeplatforminputcontextplugin.so
    platforminputcontexts/libibusplatforminputcontextplugin.so
    wayland-shell-integration/libxdg-shell.so
    wayland-decoration-client/libbradient.so
    wayland-decoration-client/libadwaita.so
    iconengines/libqsvgicon.so
    imageformats/libqsvg.so
    imageformats/libqico.so
    # The look of KDE; the name differs between versions.
    styles/breeze6.so
    styles/breeze.so
)

die() {
    printf 'make-appimage: %s\n' "$1" >&2
    exit 1
}

# The libraries a file needs, by their place. (Those that are missing here would be missing in the AppImage too.)
needed_by() {
    local list
    list="$(LC_ALL=C ldd "$1")"
    if grep -q 'not found' <<< "$list"; then
        die "$1: $(grep 'not found' <<< "$list" | tr -s ' \t\n' ' ')"
    fi
    awk '$2 == "=>" && $3 ~ /^\// { print $3 }' <<< "$list"
}

main() {
    local version folder app libraries file name image plugin
    local -a sources

    [[ -x "$STARTER" && -f "$PROGRAM" ]] || die "$PROGRAM is missing: cargo build --release"
    command -v "$APPIMAGETOOL" > /dev/null || die "appimagetool is missing (set APPIMAGETOOL)"
    version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
    mkdir -p "$OUTPUT"

    folder="$(mktemp -d)"
    # shellcheck disable=SC2064 # the value of now
    trap "rm -rf '$folder'" EXIT
    app="$folder/ExoImageViewer.AppDir"
    libraries="$app/usr/lib/exoimageviewer"
    mkdir -p "$app/usr/bin" "$libraries/qt6/plugins" "$app/usr/share/licenses/exoimageviewer"

    cp "$STARTER" "$app/usr/bin/exoimageviewer"
    cp "$PROGRAM" "$libraries/"
    # The plugins that come with the program; the mpv for videos is the one of the system, the models are loaded later.
    for plugin in video-player image-ai pdf-djvu layered-pictures ai-assistant ai-image-edit cloud-services secret-files example-program; do
        install -D -m 755 "$BUILT/$plugin" "$app/usr/bin/plugins/$plugin/$plugin"
        install -m 644 "plugins/$plugin/plugin.toml" "$app/usr/bin/plugins/$plugin/"
    done
    bash ../exocommon/tools/pack-skins.sh "$app/usr/bin"
    cp LICENSE "$app/usr/share/licenses/exoimageviewer/"
    printf '[Paths]\nPrefix = ../lib/exoimageviewer\nPlugins = qt6/plugins\n' > "$app/usr/bin/qt.conf"
    sources=("$STARTER" "$PROGRAM")
    for name in "${PLUGINS[@]}"; do
        file="$QT_PLUGINS/$name"
        if [[ ! -f "$file" ]]; then
            printf 'make-appimage: left out, not installed here: %s\n' "$name" >&2
            continue
        fi
        install -D "$file" "$libraries/qt6/plugins/$name"
        sources+=("$file")
    done
    for file in "${sources[@]}"; do
        needed_by "$file"
    done | sort -u | while read -r file; do
        name="$(basename "$file")"
        [[ "$name" =~ $SYSTEM_LIBRARIES ]] || cp -L "$file" "$libraries/$name"
    done

    # The start part of the AppImage runs AppRun; menus read the desktop file and the icon beside it.
    ln -s usr/bin/exoimageviewer "$app/AppRun"
    cp ui/icons/own/exoimageviewer.svg "$app/exoimageviewer.svg"
    # (This one has to be a PNG.)
    cp ui/icons/own/exoimageviewer.png "$app/.DirIcon"
    cat > "$app/exoimageviewer.desktop" <<- DESKTOP
		[Desktop Entry]
		Type=Application
		Name=ExoImageViewer
		GenericName=Image Viewer
		Comment=Fast image viewer with screenshots
		Exec=exoimageviewer %F
		Icon=exoimageviewer
		Categories=Graphics;Viewer;
		MimeType=image/jpeg;image/png;image/webp;image/gif;image/bmp;image/tiff;image/svg+xml;image/jxl;image/heic;image/heif;image/avif;image/vnd.adobe.photoshop;application/x-krita;image/openraster;image/x-xcf;application/pdf;
		X-AppImage-Version=$version
	DESKTOP

    # The name tells the version: update scripts compare it with the newest release.
    image="exoimageviewer-$version-linux-x86_64.AppImage"
    # (Unpacks itself: works without FUSE, too.)
    ARCH=x86_64 VERSION="$version" "$APPIMAGETOOL" --appimage-extract-and-run --no-appstream "$app" "$folder/$image"
    chmod +x "$folder/$image"
    mv -f "$folder/$image" "$OUTPUT/$image"
    (cd "$OUTPUT" && sha256sum "$image" > SHA256SUMS.txt)

    printf '%s/%s\n' "$OUTPUT" "$image"
    printf 'needs glibc %s or newer\n' "$(find "$app" -type f \( -name '*.so*' -o -name exoimageviewer -o -name video-player -o -name image-ai -o -name pdf-djvu -o -name layered-pictures -o -name ai-assistant -o -name ai-image-edit -o -name cloud-services -o -name secret-files -o -name example-program \) -print0 |
        xargs -0 objdump -T 2> /dev/null | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -n 1 | cut -d_ -f2)"
}

main "$@"
