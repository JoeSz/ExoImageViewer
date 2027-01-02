#!/usr/bin/env bash
# Puts the Windows program together:
#   OUTPUT/exoimageviewer.exe and OUTPUT/plugins/NAME/            ready to run
#   OUTPUT/exoimageviewer-VERSION-windows-x86_64.zip              for the download page; "Update now" reads it, too
#
# Usage: pack-windows.sh [OUTPUT_FOLDER]     after `cargo build --release --target x86_64-pc-windows-gnu`, in the project
# folder. Needs zip or bsdtar.

set -euo pipefail

BUILT="${CARGO_TARGET_DIR:-target}/x86_64-pc-windows-gnu/release"
OUTPUT="${1:-dist/windows}"
PLUGINS=(video-player image-ai pdf-djvu layered-pictures ai-assistant ai-image-edit cloud-services secret-files example-program)

main() {
    local version folder archive file plugin
    version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
    if ! grep -aq "ExoImageViewer/$version " "$BUILT/exoimageviewer.exe"; then
        printf '%s: the program was not built with version %s\n' "$0" "$version" >&2
        exit 1
    fi
    mkdir -p "$OUTPUT"
    archive="$(realpath "$OUTPUT")/exoimageviewer-$version-windows-x86_64.zip"
    # Only libraries of Windows itself, none of MinGW.
    for file in "$BUILT/exoimageviewer.exe" "${PLUGINS[@]/#/$BUILT/}"; do
        [[ "$file" == *.exe ]] || file+=".exe"
        if x86_64-w64-mingw32-objdump -p "$file" | grep -iE 'DLL Name: (libgcc|libstdc|libwinpthread)'; then
            printf 'pack-windows: %s needs a library of MinGW\n' "$file" >&2
            exit 1
        fi
    done
    folder="$(mktemp -d)"
    # shellcheck disable=SC2064 # the value of now
    trap "rm -rf '$folder'" EXIT
    for file in "$OUTPUT" "$folder/exoimageviewer"; do
        mkdir -p "$file"
        cp "$BUILT/exoimageviewer.exe" "$file/"
        for plugin in "${PLUGINS[@]}"; do
            mkdir -p "$file/plugins/$plugin"
            cp "$BUILT/$plugin.exe" "plugins/$plugin/plugin.toml" "$file/plugins/$plugin/"
        done
        # This one is loaded down on request: only its description comes with the program (src/downloads.rs).
        mkdir -p "$file/plugins/text-documents"
        cp plugins/text-documents/plugin.toml "$file/plugins/text-documents/"
        bash ../exocommon/tools/pack-skins.sh "$file"
    done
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
