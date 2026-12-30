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

cp -R -- "$sources/src" "$build/"
cp -- "$sources/settings.gradle.kts" "$sources/build.gradle.kts" "$build/"
cp -- "$toolkit/src/Button.stories.json" "$build/"

"$1" --backend compose \
    --interface "$toolkit/src/Button.mil" \
    --layout "$toolkit/src/Button.mll" \
    --style "$toolkit/src/Button.light.msl" \
    --package-manifest "$toolkit/mosaic-package.toml" \
    --package-search-path "$packages" \
    --output "$build/src/main/kotlin/Button.kt"

gradle --no-daemon --console=plain --project-dir "$build" run
