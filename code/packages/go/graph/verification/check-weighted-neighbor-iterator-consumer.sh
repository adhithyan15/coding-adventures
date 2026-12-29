#!/usr/bin/env bash
set -euo pipefail

package_dir=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
cp -- "$package_dir/verification/weighted-neighbor-iterator-consumer/main.go.txt" "$scratch/main.go"
cat > "$scratch/go.mod" <<MOD
module example.com/weighted-neighbor-iterator-consumer

go 1.23

require github.com/adhithyan15/coding-adventures/code/packages/go/graph v0.0.0
replace github.com/adhithyan15/coding-adventures/code/packages/go/graph => $package_dir
MOD
(cd "$scratch" && GOWORK=off GOPROXY=off GOSUMDB=off go mod tidy &&
  GOWORK=off GOPROXY=off GOSUMDB=off go vet -mod=readonly ./... &&
  GOWORK=off GOPROXY=off GOSUMDB=off go run -mod=readonly .)
