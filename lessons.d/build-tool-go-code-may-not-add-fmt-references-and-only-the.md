---
category: Testing & coverage
---

# Build-tool Go code may not add fmt references, and only the root package test shows it

**What went wrong.** A change to `internal/cmdrender` added `fmt.Errorf` calls.
Its own tests passed at full coverage and `go vet` was clean. `go test .` then
failed `TestFmtRatchet`, which counts `fmt` references per directory against
`fmt_ratchet_baseline_test.go` (KILN18 §3.5.1).

**Do differently.** In the build tool, return a `Problem`/`*Error` value with
sentences in the package's `messages.go`. Run `go test ./...`, or at least
`go test -run Ratchet .`, after touching any package, not only that package's
tests.
