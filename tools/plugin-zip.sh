#!/usr/bin/env bash
# Packs a plugin that does not come with the program but is loaded down by it (src/downloads.rs), and prints what the program
# has to know about it. The program is built after that:
#   CARGO_PROFILE_RELEASE_LTO=fat CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1 cargo build --release -p text-documents   # (smaller)
#   export EXOIMAGEVIEWER_TEXT_DOCUMENTS="$(bash tools/plugin-zip.sh text-documents linux-x86_64 target/release/text-documents out)"
#   cargo build --release
#
# Usage: plugin-zip.sh PLUGIN SYSTEM PROGRAM OUTPUT_FOLDER     in the project folder. Needs zip or bsdtar.
#   OUTPUT_FOLDER/PLUGIN-SYSTEM.zip   the program and its plugin.toml; can also be unpacked by hand into plugins/PLUGIN/
# Prints: the name of the archive, where the packed program begins in it, its packed size, its size, its SHA-256.

set -euo pipefail

# A number of COUNT bytes at place AT of FILE, the smallest byte first.
number() {
    local file="$1" at="$2" count="$3" value=0 place=1 byte
    for byte in $(od -An -v -tu1 -j "$at" -N "$count" "$file"); do
        value=$((value + byte * place))
        place=$((place * 256))
    done
    printf '%s\n' "$value"
}

sum_of() {
    if command -v sha256sum > /dev/null; then
        sha256sum "$1"
    else
        shasum -a 256 "$1"
    fi | cut -d ' ' -f 1
}

main() {
    local plugin="$1" system="$2" program="$3" output="$4" folder archive name list packed size
    folder="$(mktemp -d)"
    # shellcheck disable=SC2064 # the value of now
    trap "rm -rf '$folder'" EXIT
    name="$(basename "$program")"
    mkdir -p "$output" "$folder/$plugin"
    archive="$(cd "$output" && pwd)/$plugin-$system.zip"
    cp "$program" "plugins/$plugin/plugin.toml" "$folder/$plugin/"
    chmod 755 "$folder/$plugin/$name"
    rm -f "$archive"
    # (The program is the first file in it: its head begins at 0.)
    (
        cd "$folder"
        if command -v zip > /dev/null; then
            zip -q -9 -X "$archive" "$plugin/$name" "$plugin/plugin.toml"
        else
            bsdtar -c -f "$archive" --format zip "$plugin/$name" "$plugin/plugin.toml"
        fi
    )
    # The list at the end has the sizes in any case, the head of the file only with some programs.
    list="$(number "$archive" "$(($(wc -c < "$archive") - 6))" 4)"
    packed="$(number "$archive" $((list + 20)) 4)"
    size="$(number "$archive" $((list + 24)) 4)"
    if [[ "$(number "$archive" $((list + 10)) 2)" != 8 || "$size" != "$(($(wc -c < "$program")))" ]]; then
        printf 'plugin-zip: %s is packed in an unexpected way\n' "$archive" >&2
        exit 1
    fi
    printf '%s %s %s %s %s\n' "$(basename "$archive")" \
        "$((30 + $(number "$archive" 26 2) + $(number "$archive" 28 2)))" "$packed" "$size" "$(sum_of "$program")"
}

main "$@"
