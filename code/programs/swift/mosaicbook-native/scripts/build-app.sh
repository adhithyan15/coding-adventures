#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 2 || "$(uname -s)" != Darwin || "$2" != *.app ]]; then
    echo "On macOS, run: $0 /path/to/mosaic-compile /path/to/MosaicBook.app" >&2
    exit 2
fi

output="$2"
if [[ -e "$output" || -L "$output" ]]; then
    echo "Choose a new app bundle path. The existing path is $output." >&2
    exit 2
fi

program="$(cd -- "$(dirname -- "$0")/.." && pwd)"
code="$(cd -- "$program/../../.." && pwd)"
packages="$code/packages/mosaic"
toolkit="$packages/mosaic-pkg-toolkit"
staging="$(mktemp -d)"
trap 'rm -rf -- "$staging"' EXIT
bundle="$staging/MosaicBook Native.app"

mkdir -p -- "$bundle/Contents/MacOS" "$bundle/Contents/Resources"
cp -- "$program/App/Info.plist" "$bundle/Contents/Info.plist"
cp -- "$program/Fixtures/Button.stories.json" "$bundle/Contents/Resources/Button.stories.json"

"$1" --backend swiftui \
    --interface "$toolkit/src/Button.mil" \
    --layout "$toolkit/src/Button.mll" \
    --style "$toolkit/src/Button.light.msl" \
    --package-manifest "$toolkit/mosaic-package.toml" \
    --package-search-path "$packages" \
    --output "$staging/ButtonView.swift"

"$1" --backend swiftui \
    --interface "$program/Fixtures/NativeDefaultButton.mil" \
    --layout "$program/Fixtures/NativeDefaultButton.mll" \
    --package-manifest "$toolkit/mosaic-package.toml" \
    --package-search-path "$packages" \
    --output "$staging/NativeDefaultButtonView.swift"

swiftc -target "$(uname -m)-apple-macosx14.0" -parse-as-library \
    "$staging/ButtonView.swift" "$staging/NativeDefaultButtonView.swift" \
    "$program/Sources/MosaicBookStories/ButtonStories.swift" \
    "$program/App/MosaicBookNative.swift" -o "$bundle/Contents/MacOS/MosaicBookNative"

mkdir -p -- "$(dirname -- "$output")"
mv -- "$bundle" "$output"
