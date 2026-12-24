#!/usr/bin/env bash
# Puts the Linux program together:
#   OUTPUT/exoimageviewer/                               the program, ready to run:
#       exoimageviewer                                   the starter, this one is clicked
#       exoimageviewer.app                               the program (src/starter.rs loads it)
#       plugins/video-player/                            the plugin that comes with it
#   OUTPUT/exoimageviewer-VERSION-linux-x86_64.tar.gz    all of it for the download page; "Update now" reads it, too
#
# Usage: pack-linux.sh [OUTPUT_FOLDER]     after `cargo build --release`, in the project folder

set -euo pipefail

BUILT="${CARGO_TARGET_DIR:-target}/release"
OUTPUT="${1:-dist/linux}"
PLUGIN="plugins/video-player"

main() {
    local version folder archive
    version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
    folder="$OUTPUT/exoimageviewer"
    archive="$OUTPUT/exoimageviewer-$version-linux-x86_64.tar.gz"
    mkdir -p "$folder/$PLUGIN"

    # (Under a new name first: a program that runs from there keeps its old files.)
    install -m 755 "$BUILT/exoimageviewer" "$folder/.starter-new"
    install -m 644 "$BUILT/libexoimageviewer_app.so" "$folder/.program-new"
    mv -f "$folder/.program-new" "$folder/exoimageviewer.app"
    mv -f "$folder/.starter-new" "$folder/exoimageviewer"
    install -m 755 "$BUILT/video-player" "$folder/$PLUGIN/.new"
    mv -f "$folder/$PLUGIN/.new" "$folder/$PLUGIN/video-player"
    install -m 644 "$PLUGIN/plugin.toml" "$folder/$PLUGIN/"

    tar --create --format=ustar --owner=0 --group=0 --numeric-owner -C "$OUTPUT" \
        exoimageviewer/exoimageviewer exoimageviewer/exoimageviewer.app \
        "exoimageviewer/$PLUGIN/plugin.toml" "exoimageviewer/$PLUGIN/video-player" | gzip -9 > "$archive.new"
    mv -f "$archive.new" "$archive"
    ls -l "$folder" "$archive"
}

main "$@"
