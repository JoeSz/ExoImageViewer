#!/usr/bin/env bash
# Puts the Windows program together:
#   OUTPUT/exoimageviewer.exe and OUTPUT/plugins/video-player/    ready to run
#   OUTPUT/exoimageviewer-VERSION-windows-x86_64.zip              for the download page; "Update now" reads it, too
#
# Usage: pack-windows.sh [OUTPUT_FOLDER]     after `cargo build --release --target x86_64-pc-windows-gnu`, in the project
# folder. Needs zip or bsdtar.

set -euo pipefail

BUILT="${CARGO_TARGET_DIR:-target}/x86_64-pc-windows-gnu/release"
OUTPUT="${1:-dist/windows}"
PLUGIN="plugins/video-player"

main() {
    local version folder archive file
    version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
    mkdir -p "$OUTPUT/$PLUGIN"
    archive="$(realpath "$OUTPUT")/exoimageviewer-$version-windows-x86_64.zip"
    # Only libraries of Windows itself, none of MinGW.
    for file in "$BUILT/exoimageviewer.exe" "$BUILT/video-player.exe"; do
        if x86_64-w64-mingw32-objdump -p "$file" | grep -iE 'DLL Name: (libgcc|libstdc|libwinpthread)'; then
            printf 'pack-windows: %s needs a library of MinGW\n' "$file" >&2
            exit 1
        fi
    done
    cp "$BUILT/exoimageviewer.exe" "$OUTPUT/"
    cp "$BUILT/video-player.exe" "$PLUGIN/plugin.toml" "$OUTPUT/$PLUGIN/"

    folder="$(mktemp -d)"
    # shellcheck disable=SC2064 # the value of now
    trap "rm -rf '$folder'" EXIT
    mkdir -p "$folder/exoimageviewer/$PLUGIN"
    cp "$BUILT/exoimageviewer.exe" "$folder/exoimageviewer/"
    cp "$BUILT/video-player.exe" "$PLUGIN/plugin.toml" "$folder/exoimageviewer/$PLUGIN/"
    rm -f "$archive"
    cd "$folder"
    if command -v zip > /dev/null; then
        zip -q -r -X "$archive" exoimageviewer
    else
        bsdtar -c -f "$archive" --format zip exoimageviewer
    fi
    ls -l "$archive"
}

main "$@"
