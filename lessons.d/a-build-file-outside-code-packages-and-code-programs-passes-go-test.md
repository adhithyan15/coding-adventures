---
category: BUILD files & dependency management
---

# A BUILD file outside code/packages and code/programs passes go test but fails the build tool's hash step

PR #22621 added a Go module with a BUILD at `code/kiln/plugins/npm`. Every
local `go test` passed, but CI stopped with
`Error: HASH_PACKAGE_FAILED "unknown/npm"`: the build tool infers a package's
language from `code/packages/<lang>` or `code/programs/<lang>`, and an
`unknown` package can be neither hashed nor given dependency edges.

The fix admits `code/kiln/plugins/<name>` in discovery and the hasher. When a
change adds a BUILD anywhere else, run the build tool itself before pushing:
`build-tool -root . -force -language all -emit-plan plan.json`, then
`build-tool -root . -plan-file plan.json -language all -dry-run`. It needs a
full checkout; a sparse worktree fails the orphan checks first.
