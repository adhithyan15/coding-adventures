#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 1 ]]; then
    echo "Usage: $0 /path/to/mosaic-compile" >&2
    exit 2
fi

sources="$(cd -- "$(dirname -- "$0")" && pwd)"
packages="$(cd -- "$sources/../../../.." && pwd)/mosaic"
toolkit="$packages/mosaic-pkg-toolkit"
build="$(mktemp -d)"
trap 'rm -rf -- "$build"' EXIT

"$1" --backend swiftui \
    --interface "$toolkit/src/Button.mil" \
    --layout "$toolkit/src/Button.mll" \
    --style "$toolkit/src/Button.light.msl" \
    --package-manifest "$toolkit/mosaic-package.toml" \
    --package-search-path "$packages" \
    --output "$build/ButtonView.swift"

swiftc -parse-as-library -module-name SwiftUI -emit-module -emit-object \
    -emit-module-path "$build/SwiftUI.swiftmodule" \
    "$sources/FakeSwiftUI.swift" -o "$build/FakeSwiftUI.o"
swiftc -parse-as-library -I "$build" "$build/ButtonView.swift" "$sources/CheckButton.swift" \
    "$build/FakeSwiftUI.o" -o "$build/check-button"
"$build/check-button" "$toolkit/src/Button.stories.json"
