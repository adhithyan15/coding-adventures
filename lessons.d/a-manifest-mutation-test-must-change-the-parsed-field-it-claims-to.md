---
category: Testing & coverage
---

# A manifest mutation test must change the parsed field it claims to test

A lane-loader regression test replaced the literal toolchain version `3.13.18`
inside checked-in evidence. The manifest had been regenerated with `3.12.14`, so
`replacen` returned the original bytes. Its changed-field assertion failed
before either the version-ignored digest or the loader control ran.

Parse the temporary manifest with its strict JSON value model, read the current
field, derive a distinct replacement from that value, and assert the parsed
field changed. Serialize the modified value and verify the JSON round trip is
equal to the expected tree, so unrelated evidence fields remain unchanged.
Keep the positive version-ignored and negative name-bound digest controls.
