#!/usr/bin/env bash
# UI97 brick 26: regenerate code39-parity.tsv from the old TypeScript page.
#
# Prerequisite: the page's dependencies are installed (see README.md).
# The generator is copied into the page's tests/ directory so that it resolves
# modules exactly as the page does, and is removed again on the way out.
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
page="$here/../../../programs/typescript/code39-visualizer"
copy="$page/tests/zz-ui97-parity-generator.test.tsx"

if [ -e "$copy" ]; then
  echo "refusing to overwrite $copy" >&2
  exit 1
fi
trap 'rm -f "$copy"' EXIT
cp "$here/generate.parity.tsx" "$copy"
cd "$page"
npx --no-install vitest run tests/zz-ui97-parity-generator.test.tsx
