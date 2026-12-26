#!/bin/sh
# Regenerates the fixtures of rangejudge_test.go from the *.ts files here, with
# the real compiler and runtime, run by hand:
#
#	sh generate.sh <dir holding node_modules with typescript and @types/node>
#
# Each case is compiled as src/lz77.ts of a scratch package and run with the
# same flags the pack uses.  From the raw coverage only the planted script's
# entries are kept, and its URL is rewritten to file:///work/.  Nothing in the
# build or in a test runs this.
#
# Each case also records the version of node that made it (node-version), which
# a test compares with the pack's pin.  Run this again whenever the pin moves,
# with that node first on PATH.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
modules=$(cd "$1" && pwd)/node_modules
for source in "$here"/*.ts; do
  name=$(basename "$source" .ts)
  work=$(mktemp -d)
  mkdir -p "$work/src" "$work/tests" "$here/$name"
  ln -s "$modules" "$work/node_modules"
  cp "$source" "$work/src/lz77.ts"
  printf '{"type":"module"}\n' > "$work/package.json"
  cat > "$work/tests/plant.test.ts" <<'TEST'
import { test } from "node:test";
import { score } from "../src/lz77.js";
test("plant", () => { score(0); score(100); });
TEST
  cat > "$work/tsconfig.json" <<'CONFIG'
{"compilerOptions":{"target":"ES2022","module":"ESNext","moduleResolution":"bundler","strict":true,"sourceMap":true,"outDir":"dist-unit","rootDir":".","types":["node"]},"files":["src/lz77.ts","tests/plant.test.ts"]}
CONFIG
  (
    cd "$work"
    node node_modules/typescript/bin/tsc -p tsconfig.json
    NODE_V8_COVERAGE="$work/raw" node --enable-source-maps --experimental-test-coverage \
      --test-coverage-include='dist-unit/src/**' --test-coverage-include='src/**/*.ts' \
      --test-reporter=lcov --test-reporter-destination=lcov.info \
      --test dist-unit/tests/plant.test.js
    cp dist-unit/src/lz77.js dist-unit/src/lz77.js.map lcov.info "$here/$name/"
    node --version > "$here/$name/node-version"
    node -e '
      const fs = require("fs"), result = [];
      for (const f of fs.readdirSync("raw")) {
        for (const s of JSON.parse(fs.readFileSync("raw/" + f)).result) {
          if (s.url.endsWith("/dist-unit/src/lz77.js")) {
            result.push({ url: "file:///work/dist-unit/src/lz77.js", functions: s.functions });
          }
        }
      }
      fs.writeFileSync(process.argv[1], JSON.stringify({ result }) + "\n");
    ' "$here/$name/v8.json"
  )
  rm -rf "$work"
done
