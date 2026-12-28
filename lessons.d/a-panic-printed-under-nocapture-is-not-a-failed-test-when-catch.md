---
category: Testing & coverage
---

# A panic printed under --nocapture is not a failed test when catch_unwind asked for it

An issue reported three `http1-client` tests failing on Windows, one blamed on
CRLF and one on a counter shared between parallel tests. Only one had failed.
The other two were negative controls: they call `catch_unwind` on code that
must panic, and `BUILD` passes `--nocapture`, so the expected messages were
printed. Cargo's stderr also arrives apart from the `test ... ok` lines on
stdout, which made the panics look like a separate first attempt. Linux prints
the same messages.

The real failure was a path cut at `/`, which on Windows removes the whole of
`CARGO_MANIFEST_DIR` at the first `..`.

### What to do differently

- Read the `test <name> ... ok|FAILED` line and the `failures:` list before
  treating a `panicked at` line as a failure.
- Before explaining a CI-only failure, run the same command locally and compare
  the output.
