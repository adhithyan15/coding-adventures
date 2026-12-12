---
category: Testing & coverage
---

# A refusal test should assert the producer's stable semantic reason

While adding the symlink-retarget regression, I expected the closure parser to
say "array of tables." It instead reported the stable higher-level category
"declares a dependency table in a shape this reader does not model." The test
failed even though the intended refusal happened.

When a parser refuses malformed input, inspect the actual typed error and
assert its stable semantic category. Do not guess which diagnostic phrase a
lower-level classifier emits. Keep path attribution and the security-relevant
reason in the assertion.
