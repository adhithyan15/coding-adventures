---
category: Testing & coverage
---

# Use identical build tags for analysis and both comparison binaries

Treat the Go build context as one input shared by export discovery, the original
test binary, and the instrumented test binary. Forward build tags alongside
GOOS, GOARCH, the pinned toolchain, and the explicit child environment. Check
the actual command arguments at all three boundaries.

Forwarding tags only to `go list` can type-check one dependency graph while both
binaries execute another. A passing comparison then cannot establish that the
analyzed context was the executed context. Keep the earlier candidate and its
results bound to their original source hash, correct the context handoff, and
validate the corrected source again.
