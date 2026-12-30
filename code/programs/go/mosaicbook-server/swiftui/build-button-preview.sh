#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 2 || "$(uname -s)" != Darwin ]]; then
    echo "On macOS, run: $0 /path/to/mosaic-compile /path/to/swiftui-button-preview" >&2
    exit 2
fi

sources="$(cd -- "$(dirname -- "$0")" && pwd)"
code="$(cd -- "$sources/../../../.." && pwd)"
packages="$code/packages/mosaic"
toolkit="$packages/mosaic-pkg-toolkit"
build_dir="$(mktemp -d)"
trap 'rm -rf -- "$build_dir"' EXIT

"$1" --backend swiftui \
    --interface "$toolkit/src/Button.mil" \
    --layout "$toolkit/src/Button.mll" \
    --style "$toolkit/src/Button.light.msl" \
    --package-manifest "$toolkit/mosaic-package.toml" \
    --package-search-path "$packages" \
    --output "$build_dir/ButtonView.swift"

swiftc -target "$(uname -m)-apple-macosx14.0" -parse-as-library \
    "$build_dir/ButtonView.swift" "$sources/ButtonPreview.swift" -o "$2"
