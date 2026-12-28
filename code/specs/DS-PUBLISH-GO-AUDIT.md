# DS-PUBLISH-GO-AUDIT — Go module publication inventory

**Status:** source audit on `origin/main` `5972d850c8682fc2ceee4c4686f9458d217b8d13`. This document does not authorize a tag, registry request, or owner approval. The release design in [VER31a](VER31a-registry-publishing.md) remains a draft for owner review.

## What was inspected

The exact main tree has 628 `code/packages/go/*/go.mod` files. Every one declares a `module` path and a `go` language version. The versions are 1.26 (449 modules), 1.23 (140), 1.22 (17), 1.21 (9), 1.20 (7), 1.26.1 (4), and 1.24 (2). These `go` directives set toolchain/language compatibility, **not** a distributable module version. Of the 628 manifests, 460 have a `replace` directive and 458 have a `v0.0.0` requirement; all 458 are among the 460. Counts are structural inventory, not a test of whether each dependency is available from a registry.

The seven declarations below differ from `github.com/adhithyan15/coding-adventures/<manifest directory>`. They may be intentional alternate ownership or stale placeholders. Publication needs an explicit path/ownership decision for each; this audit does not rewrite them.

| Directory | Declared module |
|---|---|
| `ed25519` | `github.com/example/coding-adventures/code/packages/go/ed25519` |
| `x25519` | `github.com/example/coding-adventures/code/packages/go/x25519` |
| `json-rpc` | `github.com/coding-adventures/json-rpc` |
| `json-serializer` | `github.com/coding-adventures/json-serializer` |
| `json-value` | `github.com/coding-adventures/json-value` |
| `ls00` | `github.com/coding-adventures/ls00` |
| `rpc` | `github.com/coding-adventures/rpc` |

## Data-structure slice

| Package | Exact-tree location and manifest | Dependency observation |
|---|---|---|
| Graph | Main: `code/packages/go/graph/go.mod`, matching GitHub module path, `go 1.23` | No `require` or `replace` in this manifest. The graph work on warehouse branches is not thereby merged or released. |
| Built-in-map HashMap | Main: `code/packages/go/hash-map/go.mod`, matching path, `go 1.23` | No `require` or `replace` in this manifest. |
| Separate chaining / open addressing | Warehouse branch `warehouse/go-concurrent-hashmap-variants@eb80874dd8923bf6b8764a28b8ffcec5d0b9edf2`, absent from main, `go 1.26` | Each requires sibling `hash-functions v0.0.0` and replaces it with a local path. |
| Concurrent adapter | Same warehouse tree, absent from main, `go 1.26` | Requires `hash-map v0.0.0` with a local replace. |
| Concurrent backend variants | Same warehouse tree, absent from main, `go 1.26` | Requires chaining, open addressing, and indirect hash-functions at `v0.0.0`, with local replaces. |
| Paired benchmark consumer | Same warehouse tree, absent from main, `go 1.26` | Local replaces let it test all five dependencies; it is evidence of a local source consumer only. |

Go ignores a dependency module's own `replace` directives when that module is consumed externally. The source-local `replace` and `v0.0.0` setup enables this repository's builds and external *local-replace* consumers, but it does not establish that a versioned dependency closure can be resolved from a public module proxy. The repository needs real versioned sibling dependencies in leaf-to-root order before those dependent modules are tagged. The dependency-free graph and HashMap manifests avoid that particular blocker, but still need the release controls and installed-consumer evidence below.

## Release path observed

- `.github/workflows/publish.yml` currently routes only `python/`, `ruby/`, `rust/`, and `typescript/` release tags. Its `workflow_dispatch` input accepts only Rust and TypeScript packages, and its gate job has no Go language path. There is no Go publish job; a Go module would use a repository tag and the Go module proxy rather than an artifact upload.
- [VER31a §3.2 and §3.4](VER31a-registry-publishing.md) *propose* subdirectory tags shaped `code/packages/go/<dir>/vX.Y.Z`, a pre-tag gate, owner-run signed-tag helper, owner-only ruleset, and observer. The referenced `code/scripts/go_release_tag.sh` is absent from exact main. The draft says the Go proxy/tag behavior must be verified before implementation. No owner ruleset, gate run, helper, or signer status is certified by this audit.
- An exact remote `git ls-remote --tags origin` query found zero refs under `refs/tags/code/packages/go/` at audit time. This is a tag observation, not an exhaustive statement about every possible pseudo-version or mirror.

## Evidence boundary and release order

The graph and map package tests, bounded models/fuzz campaigns, race checks, and `replace`-based external modules establish source behavior for the reviewed trees they ran on. They do not establish a tag on main, a proxy-resolved dependency, or a consumer installing a tagged module with `GOPROXY` and no local replace. A successful branch push or PR merge is likewise not registry publication.

For a Go module release, first merge the chosen source and settle path/ownership and real-version dependency closure; then implement and falsify the exact-SHA pre-tag gate/helper and owner-only signed-tag controls from the reviewed release design; then obtain owner review and create the tag through that process. Finally test a fresh consumer with no `replace` against the exact tagged version and record the proxy/checksum response. The owner must review the irreversible tag action; this audit does not perform any of these release steps.

Open work is recorded in [the data-structures backlog](data-structures-backlog.md): Go pre-tag gate/helper and owner controls; versioned dependency closure; per-package divergent module path decisions; and tagged/proxy-installed consumer evidence. SAT solving is not relevant to this source and release-state inventory. See [the verification receipt](DS-PUBLISH-GO-AUDIT-VERIFICATION.md) for reproducible bounded checks.
