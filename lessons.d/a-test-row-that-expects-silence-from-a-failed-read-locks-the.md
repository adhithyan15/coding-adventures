---
category: TypeScript / JavaScript
---

# A test row that expects silence from a failed read locks the fail-open in

Seventeen `unix-tools` wrapped the read of standard input in a bare `catch` that
carried on, so `cat < somedir` exited 0 with no output (#23981, #23994). The
tests had a case for it, but it asserted the silence (`{ out: "" }`, or even
`code: 0`), so coverage was high and the loss looked intended.

The fix is one reader, `readStandardInput`, that reports, sets the status and
returns null for the caller to handle. When writing a case for a failing
dependency, assert the non-zero status and the message. A case that asserts
only "no output" cannot tell failure from empty input.
