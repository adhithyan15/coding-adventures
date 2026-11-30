---
category: Testing & coverage
---

# Buffered logs do not identify a failing child process capture

**What went wrong.** An initial D180 note attributed earlier package-level BUILD
Cargo lock messages and a 12.57-second development build to a 1,200-second
failed negative-control command. The exact captured child result for the LZW
control contained TAP output and empty stderr. Those earlier messages belonged
to other commands in a buffered package log; they did not establish that this
control waited for Cargo or timed out. Root's scoped capture check corrected the
causal claim before it was recorded as a source finding.

**What fixed it.** Keep each child command's stdout/stderr, start/end markers,
exit status, and invocation identity together. Attribute a wait or failure only
when those markers prove it came from that exact child. A package-level buffer
can show what happened during a package run, but cannot replace the individual
process capture when diagnosing one control.

**What to do next time.** Preserve the exact command and per-process capture
before summarizing a long log. If the target child has empty stderr, report that
fact; do not fill the gap with unrelated earlier Cargo output or timestamps.
