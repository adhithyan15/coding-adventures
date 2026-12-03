# KILN-S22: Verify external Go test-cache inputs

**Status:** Implemented; focused local checks passed; hosted platform validation pending.

## Existing command and test

At the base used for this proposal, `code/programs/go/kiln/BUILD` runs:

```text
go build -o kiln .
go vet ./...
go test ./... -cover
```

The module path in `code/programs/go/kiln/go.mod` is `github.com/adhithyan15/coding-adventures/code/programs/go/kiln`. Go 1.26.1 `go list` reports `internal/key`'s `.Root` and `.Module.Dir` as that module directory. The BUILD's `go test ./... -cover` uses package-list mode and omits `-count=1`; successful results are cacheable. The existing lesson `run-go-test-with-count-1-after-editing-a-data-file-the.md` records a prior cached pass hiding a changed external registry.

Use the real test `internal/key.TestGoldenFileRoundTrips` in `code/programs/go/kiln/internal/key/key_test.go:230`. Its `vectorPath` is `../../../../../specs/fixtures/kiln/key-vectors-v1.json`, outside the Go module. The test reads and parses the complete committed vector file, then calls `vf.Verify()` at lines 239–240. Changing one valid `key_hex` nibble makes `vf.Verify()` fail with `valid <vector-name>: key mismatch` (`internal/key/vectors.go:265–266`). This is the expected uncached failure. No vector is removed or replaced.

## Bounded witness procedure

Run only after root and Astra accept this spec, against base commit `b9ec0b92a0f0f6ee0ed53a86856d2373ebb164d9`, in the full-corpus checkout at `/workspace/coding-adventures/.codex/worktrees/kiln-program-test-cache/code/programs/go/kiln`. Record the approved spec HEAD used for the run. Use Go 1.26.1, `GOTOOLCHAIN=local`, `GOFLAGS=-mod=readonly`, an isolated owned `GOCACHE`, and an unchanged working directory and environment. Record a digest of the safe environment inputs and Go version; do not dump environment values or use the shared Go cache.

Before warming the cache, save the fixture's exact bytes, mode, and modification time. Append one JSON whitespace byte to its end. This leaves the vector data valid and makes the checkout dirty before the first cache entry is made, so the VCS dirty-state indicator is the same during the baseline and mutation. Confirm only this fixture path is dirty.

Use the same package-list command throughout, retaining coverage and selecting only the existing test:

```sh
go test ./internal/key -cover -run '^TestGoldenFileRoundTrips$'
```

1. Run once to populate the owned cache, then run unchanged and confirm the output reports `(cached)`. Stop if this cached control is not observed.
2. Change exactly one byte: in the first valid vector named `minimal`, change the first hexadecimal digit of `key_hex` from `2` to `0`. The committed value begins `2f68669e...`. Preserve valid JSON, digest length, all other fixture bytes, and the same single dirty path.
3. Run the identical command again and record whether it returns a cached pass. A cached pass despite the changed key is the stale-result witness; an uncached failure is a contrary result and must be reported as such.
4. Run the same command with only `-count=1` added. It must execute the test and fail at the existing `vf.Verify()` assertion (`key_test.go:239–240`) with `valid minimal: key mismatch: got 2f68669e... want 0f68669e...` from `vectors.go:265–266`.
5. In a `finally`/trap path, restore the original fixture bytes, mode, and modification time exactly, then verify their saved values and the original VCS status. With the fixture restored, run the `-count=1` command and confirm the positive test passes. After retaining the raw evidence and confirming all child processes exited, remove only the owned temporary cache. Preserve this worktree, branch, and all unpublished commits until the coordinator authorizes normal cleanup after the PR is merged or closed.

The regular BUILD command, all real source and vectors, test inventory, package graph, validation, and platform coverage remain unchanged. This is one targeted test-cache witness, not a full `go test ./... -cover` run or a performance benchmark. Full local Kiln testing has known kernel/cgroup limitations; do not claim full local parity or use those limits to remove Mac or other platform coverage.

## Required correctness fix

The accepted witness proved that Go 1.26.1 reused a successful test result after the external key-vector fixture changed. Add `-count=1` to the existing test command in all three Kiln build recipes so every BUILD execution runs tests against the current external fixture:

```text
# BUILD
go test ./... -cover -count=1

# BUILD_windows
go test ./... -cover -count=1

# BUILD_mac
go test ./... -cover -timeout=20m -v -count=1
```

Keep each recipe's existing build and `go vet ./...` commands. Retain coverage reporting, the Mac timeout and verbose output, every test, and all platform-specific build fronts. Do not change the illustrative legacy recipe bytes in `internal/key/vectors_def_test.go`: those are static key-input fixtures, not the current package BUILD recipes. Do not alter the vector corpus, replace tests, or claim that this change improves runtime; `-count=1` prevents reuse of Go test-result cache entries while leaving compilation caching available.

Validate the changed test front with a fresh `go test ./internal/key -cover -run '^TestGoldenFileRoundTrips$' -count=1`, plus the module's existing vet/build checks and meaningful checks for all three BUILD recipe contracts. Run broader module tests where the host supports them; known local kernel/cgroup limitations must be reported rather than bypassed or treated as a positive full-suite result.

## Evidence and limit

Retain bounded command outputs, source head, Go version, safe-environment digest, original/mutant/restored fixture hashes and stat metadata, cached-control marker, cache result after mutation, forced mutation failure, restored forced pass, and final VCS status. The witness can establish whether this external fixture invalidates the Go 1.26.1 test-result cache for this test. It does not alone establish a general cache policy or a performance gain.
