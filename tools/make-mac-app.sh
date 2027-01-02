#!/usr/bin/env bash
# Puts the built macOS program into an app (ExoImageViewer.app, with its icon and the file types it opens), zipped.
#
# Usage (on a Mac, after `cargo build --release`): make-mac-app.sh arm64|x86_64 [OUTPUT_FOLDER]
# The app is signed only "ad hoc" (no Apple developer account): macOS asks at the first start, see README.md.

set -euo pipefail

ARCH="$1"
OUTPUT="${2:-dist/macos}"

main() {
    local version folder app plugin
    version="$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)"
    folder="$(mktemp -d)"
    # shellcheck disable=SC2064 # the value of now
    trap "rm -rf '$folder'" EXIT
    app="$folder/ExoImageViewer.app"
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$OUTPUT"
    cp target/release/exoimageviewer "$app/Contents/MacOS/"
    cp LICENSE "$app/Contents/Resources/"
    for plugin in video-player image-ai pdf-djvu layered-pictures ai-assistant ai-image-edit cloud-services secret-files example-program; do
        mkdir -p "$app/Contents/Resources/plugins/$plugin"
        cp "target/release/$plugin" "plugins/$plugin/plugin.toml" "$app/Contents/Resources/plugins/$plugin/"
        codesign --force --sign - "$app/Contents/Resources/plugins/$plugin/$plugin"
    done
    # This one is loaded down on request: only its description comes with the program (src/downloads.rs).
    mkdir -p "$app/Contents/Resources/plugins/text-documents"
    cp plugins/text-documents/plugin.toml "$app/Contents/Resources/plugins/text-documents/"
    bash ../exocommon/tools/pack-skins.sh "$app/Contents/Resources"
    # The biggest picture of the Windows icon; sips and iconutil are part of macOS.
    mkdir "$folder/icon.iconset"
    for size in 16 32 128 256; do
        sips -s format png -z "$size" "$size" ui/icons/own/exoimageviewer.ico \
            --out "$folder/icon.iconset/icon_${size}x${size}.png" > /dev/null
    done
    iconutil -c icns "$folder/icon.iconset" -o "$app/Contents/Resources/exoimageviewer.icns"
    cat > "$app/Contents/Info.plist" <<- PLIST
		<?xml version="1.0" encoding="UTF-8"?>
		<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
		<plist version="1.0">
		<dict>
		    <key>CFBundleName</key><string>ExoImageViewer</string>
		    <key>CFBundleIdentifier</key><string>io.github.joesz.exoimageviewer</string>
		    <key>CFBundleExecutable</key><string>exoimageviewer</string>
		    <key>CFBundleIconFile</key><string>exoimageviewer</string>
		    <key>CFBundlePackageType</key><string>APPL</string>
		    <key>CFBundleShortVersionString</key><string>$version</string>
		    <key>CFBundleVersion</key><string>$version</string>
		    <key>NSHighResolutionCapable</key><true/>
		    <key>LSMinimumSystemVersion</key><string>11.0</string>
		</dict>
		</plist>
	PLIST
    codesign --force --deep --sign - "$app"
    ditto -c -k --keepParent "$app" "$OUTPUT/exoimageviewer-$version-macos-$ARCH.zip"
    ls -l "$OUTPUT"
}

main "$@"
