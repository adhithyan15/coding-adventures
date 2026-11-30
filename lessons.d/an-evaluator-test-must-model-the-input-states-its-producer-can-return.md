---
category: CI & GitHub Actions
---

# An evaluator test must model the input states its producer can return

While adding the D199 native resolver selector, a test passed a synthetic
`../code/...` path to the CI-gate evaluator and expected it to reject the list.
The evaluator consumes paths from the repository's `git diff --no-renames -z`
reader; that reader returns tracked repository paths or a nil list when
selection cannot be trusted. The evaluator intentionally does not add a second,
stricter path grammar for arbitrary strings. The test therefore asserted a
contract the production producer does not promise.

Test the actual fail-open boundary instead: a nil changed-file list must select
every registered gate, while the real registry and emitted selector are
validated by the build-tool and workflow checks. Do not infer malformed-input
behavior from a made-up argument that cannot come from the producer.
