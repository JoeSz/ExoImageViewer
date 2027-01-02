#!/usr/bin/env bash
# Puts the Linux program together:
#   OUTPUT/exoimageviewer/                               the program, ready to run:
#       exoimageviewer                                   the starter, this one is clicked
#       exoimageviewer.app                               the program (src/starter.rs loads it)
#       plugins/NAME/                                    the plugins that come with it
#   OUTPUT/exoimageviewer-VERSION-linux-x86_64.tar.gz    all of it for the download page; "Update now" reads it, too
#
# Usage: pack-linux.sh [OUTPUT_FOLDER]     after `cargo build --release`, in the project folder

set -euo pipefail

BUILT="${CARGO_TARGET_DIR:-target}/release"
OUTPUT="${1:-dist/linux}"
PLUGINS=(video-player image-ai pdf-djvu layered-pictures ai-assistant ai-image-edit cloud-services secret-files example-program)

main() {
    local version folder archive plugin files
    version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
    if ! grep -aq "ExoImageViewer/$version " "$BUILT/libexoimageviewer_app.so"; then
        printf '%s: the program was not built with version %s\n' "$0" "$version" >&2
        exit 1
    fi
    folder="$OUTPUT/exoimageviewer"
    archive="$OUTPUT/exoimageviewer-$version-linux-x86_64.tar.gz"
    mkdir -p "$folder"

    # (Under a new name first: a program that runs from there keeps its old files.)
    install -m 755 "$BUILT/exoimageviewer" "$folder/.starter-new"
    install -m 644 "$BUILT/libexoimageviewer_app.so" "$folder/.program-new"
    mv -f "$folder/.program-new" "$folder/exoimageviewer.app"
    mv -f "$folder/.starter-new" "$folder/exoimageviewer"
    files=(exoimageviewer/exoimageviewer exoimageviewer/exoimageviewer.app)
    for plugin in "${PLUGINS[@]}"; do
        mkdir -p "$folder/plugins/$plugin"
        install -m 755 "$BUILT/$plugin" "$folder/plugins/$plugin/.new"
        mv -f "$folder/plugins/$plugin/.new" "$folder/plugins/$plugin/$plugin"
        install -m 644 "plugins/$plugin/plugin.toml" "$folder/plugins/$plugin/"
        files+=("exoimageviewer/plugins/$plugin/plugin.toml" "exoimageviewer/plugins/$plugin/$plugin")
    done

    # This one is loaded down on request: only its description comes with the program (src/downloads.rs).
    mkdir -p "$folder/plugins/text-documents"
    install -m 644 plugins/text-documents/plugin.toml "$folder/plugins/text-documents/"
    files+=(exoimageviewer/plugins/text-documents/plugin.toml)

    # The skins: only colours and pictures.
    bash ../exocommon/tools/pack-skins.sh "$folder"
    files+=(exoimageviewer/skins)

    tar --create --format=ustar --owner=0 --group=0 --numeric-owner -C "$OUTPUT" "${files[@]}" | gzip -9 > "$archive.new"
    mv -f "$archive.new" "$archive"
    ls -l "$folder" "$archive"
}

main "$@"
