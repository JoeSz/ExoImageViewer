#!/usr/bin/env bash
# Makes the one program file for Linux out of the two that cargo builds: the starter with the program behind
# it (src/starter/packed.rs reads it).
#
# Usage: pack-linux.sh [OUTPUT_FILE]     after `cargo build --release`, in the project folder

set -euo pipefail

BUILT="${CARGO_TARGET_DIR:-target}/release"
OUTPUT="${1:-dist/linux/exoimageviewer}"

main() {
    local folder
    folder="$(mktemp -d)"
    # shellcheck disable=SC2064 # the value of now
    trap "rm -rf '$folder'" EXIT

    cp "$BUILT/exoimageviewer" "$folder/exoimageviewer"
    {
        cat "$BUILT/libexoimageviewer_app.so"
        printf '%016x' "$(stat -c %s "$BUILT/libexoimageviewer_app.so")"
        printf 'EXOIVPK1'
    } >> "$folder/exoimageviewer"
    chmod 755 "$folder/exoimageviewer"
    mkdir -p "$(dirname "$OUTPUT")"
    mv -f "$folder/exoimageviewer" "$OUTPUT"
    ls -l "$OUTPUT"
}

main "$@"
