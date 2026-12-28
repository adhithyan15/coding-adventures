---
category: Compiler / VM / language pipeline
---

# A branch added to a Go hot-path helper can silently stop the compiler inlining it

Adding the F12 lazy-token checks to the Go parser's `tok()`, `memoInsert`
and `skipNewlines` pushed them over the inliner's budget, and `match` gained
a wrapper call. The token-slice path, which never re-reads, got 6-27% slower
with identical results, so only a benchmark noticed.

Fix: keep the fast helper tiny (`pos < len && lz == nil`, else an
out-of-line `tokSlow`), dispatch to the new mode at the call sites, and gate
all new work in the hot matcher on one flag it already tests. Check with
`go build -gcflags=-m 2>&1 | grep 'can inline'` before and after, and compare
instruction counts (cachegrind) rather than wall clock on a loaded machine.
