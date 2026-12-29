#!/usr/bin/env bash
set -euo pipefail

package_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT

# Pack both local runtime artifacts, then resolve the graph's semver
# disjoint-set dependency from the supplied local tarball in a fresh consumer.
npm pack --ignore-scripts --silent --pack-destination "$scratch" \
  "$package_dir/../disjoint-set" > "$scratch/disjoint-name"
npm pack --ignore-scripts --silent --pack-destination "$scratch" \
  "$package_dir" > "$scratch/graph-name"
disjoint_tar="$scratch/$(cat "$scratch/disjoint-name")"
graph_tar="$scratch/$(cat "$scratch/graph-name")"
sha256sum "$disjoint_tar" "$graph_tar"

mkdir "$scratch/consumer"
cp "$package_dir/verification/worker-consumer.ts" "$scratch/consumer/consumer.ts"
printf '{"private":true,"type":"module"}\n' > "$scratch/consumer/package.json"
cd "$scratch/consumer"
npm install --prefer-offline --ignore-scripts --no-audit --no-fund --save-exact \
  "$disjoint_tar" "$graph_tar" typescript@5.9.3 @types/node@24.19.2
npm ls --all
node node_modules/typescript/bin/tsc --strict --target ES2022 \
  --module NodeNext --moduleResolution NodeNext --types node \
  --outDir dist consumer.ts
node dist/consumer.js
