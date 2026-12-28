# DS-PUBLISH-GO-VERSIONED-CLOSURE — local map-module proxy rehearsal

**Status:** bounded local packaging experiment. It neither changes production `go.mod` files nor creates a Go tag. The Go release contract in [VER31a](VER31a-registry-publishing.md) remains a draft requiring owner review.

## Exact source and dependency order

Read the seven map-family modules from the one warehouse commit `b20d80b6d38baaf08cf44d02b958edafff49f9df` (tree `8e26206f9968582b80879ce1681fedc8cb775d24`). This source is not main. The package source bytes, except the temporary manifest copies described below, must be preserved.

| Phase | Module | Direct sibling dependencies |
|---|---|---|
| 1 | `hash-functions`, `hash-map` | none |
| 2 | `separate-chaining-hash-map`, `open-addressing-hash-map` | `hash-functions` |
| 2 | `concurrent-hash-map` | `hash-map` |
| 3 | `concurrent-hash-map-variants` | `separate-chaining-hash-map`, `open-addressing-hash-map` (plus indirect `hash-functions`) |
| Consumer | `hash-map-variants-bench` | all five preceding map modules (plus indirect `hash-functions`) |

Phase 1–3 form six versioned modules in a temporary file-backed Go module proxy. The benchmark module is copied into an independent temporary consumer root and is not published to that proxy. In temporary `go.mod` copies only, remove sibling `replace` directives and change sibling `v0.0.0` requirements to a provisional `v0.0.1`. The real manifests remain unchanged. `v0.0.1` is an experiment label, not a proposed release version or existing tag.

## Rehearsal contract

`code/scripts/go_local_proxy_closure.py` takes an exact commit SHA, expected tree SHA, a destination path that does not yet exist, and a pinned Go executable. It extracts only tracked files from the named seven module directories, writes deterministic `.mod`, `.info`, `.zip` and `list` entries for the six dependencies, and copies the benchmark module into a fresh no-`replace` consumer root. It must refuse an existing output directory, unexpected module path, unsafe source path, unrecognized local replacement, or unresolved sibling `v0.0.0`.

Run Go with fresh `GOPATH`, `GOMODCACHE`, and `GOCACHE`, `GOWORK=off`, `GOTOOLCHAIN=local`, `GOENV=off`, empty `GOFLAGS`, `CGO_ENABLED=1` for the Linux/amd64 race gate, `GOPROXY=file://<temporary proxy>`, and `GOSUMDB=off`; assert these settings through `go env -json`. From the consumer root, run `go mod download -json all`, `go list -m -json all`, `go mod verify`, `go vet ./...`, `go build ./...`, and `go test -race -count=1 ./...`. Verify that all six expected modules resolve at `v0.0.1`, each downloaded ZIP and directory lies under the fresh local cache, each has a checksum, and no module has a `Replace` object. Check the consumer's own manifest contains no `replace`. Keep the proxy/build logs outside the repository and delete them after recording bounded evidence.

The benchmark consumer's existing tests are a useful compile/behavior check; prior package receipts remain the source for deeper unit/model/fuzz evidence. This experiment tests Go's **local module proxy protocol and a provisional versioned dependency graph**. `GOSUMDB=off` explicitly means it does not test the public checksum database. It does not prove a repository tag, `proxy.golang.org` availability, a registry-installed consumer, owner approval, a release gate, or a permanent version choice. A production manifest policy and actual release sequence remain separate backlog work. SAT and fuzzing are not useful for this packaging experiment; bounded source transformation tests and clean-cache resolution are the checks.
