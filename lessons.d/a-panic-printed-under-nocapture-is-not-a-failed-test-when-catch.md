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

The first repair also read a `\` in a manifest's `path =` as `/`. That is true
of Cargo only on Windows. On Unix `..\low` names a directory, so the guard
walked `../low` while Cargo built something else, and passed.

### What to do differently

- Read the `test <name> ... ok|FAILED` line and the `failures:` list before
  treating a `panicked at` line as a failure.
- Before explaining a CI-only failure, run the same command locally and compare
  the output.
- Do not normalise input in a security check unless the tool it models does the
  same on every platform. Refuse what you cannot read the way that tool does.
- A hand-written reader in a security check needs a stated subset and a refusal
  for everything else. Trimming every quote, splitting at the first `=` and
  skipping unrecognised lines were each a guess, and each let the check pass
  over a dependency. Compare with `cargo metadata` on the awkward spelling.
  Ask too which keys make Cargo ignore another: `workspace = true` overrides
  a `path` beside it, and which other tables redirect one: `[patch]` and
  `[replace]` are not dependency tables, so the reader skipped them.
- A guard's control must be caught by that guard alone. The multi-line-string
  fixtures also tripped other refusals, so removing the guard failed nothing.
