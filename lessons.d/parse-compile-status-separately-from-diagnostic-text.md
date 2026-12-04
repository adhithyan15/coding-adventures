---
category: Compiler / VM / language pipeline
---

# Parse compile status separately from diagnostic text

The source-copy control returned `SUCCESS` together with a newline and captured
diagnostics, then compared the full string to `SUCCESS`. Compare the explicit
status prefix separately from the diagnostic body so successful compiler
messages do not look like a failed compile.

TODO: what went wrong, what the fix was, and what to do differently. Replace this line.
