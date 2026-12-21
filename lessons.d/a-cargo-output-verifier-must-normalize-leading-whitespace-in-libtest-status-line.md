---
category: CI & GitHub Actions
---

# A Cargo output verifier must normalize leading whitespace in libtest status lines

`cargo test` indents its `Running ...` target announcements. A profile verifier
that compares those lines from column zero will fail to associate otherwise
successful test events and summaries with their target, then refuse a valid
run. Normalize surrounding whitespace before parsing the fixed test protocol,
and keep a captured Cargo log in the verifier tests so formatting differences
cannot turn a completed suite into a false refusal.
