---
category: Testing & coverage
---

# A child working directory may be returned through its canonical alias

On macOS, a subprocess started with a temporary directory such as `/tmp/...`
can report its current directory as `/private/tmp/...`. The requested path and
the child’s physical current directory identify the same directory, but a
literal string comparison fails in CI.

When testing a child process’s `cwd`, compare its reported path with
`os.path.realpath(requested_cwd)` (or use filesystem identity checks while the
temporary directory still exists). Keep separate assertions for child-only
environment values and for the parent environment remaining unchanged; path
canonicalization does not weaken those checks.
