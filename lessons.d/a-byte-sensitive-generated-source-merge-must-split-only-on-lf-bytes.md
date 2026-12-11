---
category: CI & GitHub Actions
---

# A byte-sensitive generated-source merge must split only on LF bytes

Python `str.splitlines()` treats Unicode U+2028 and U+2029 inside a Go raw
string literal as line breaks. Joining those pieces writes literal LF bytes into
the source and changes the test data even though an adjacent digest pin was the
only intended edit.

For a byte-sensitive merge, use byte ranges and split only on `b"\n"`, or copy
the exact reviewed byte span from the source branch. Then compare the complete
file against the intended parent after normalizing only the authorized pin,
and run the consumer test that checks the raw-byte behavior. A digest check
alone will not detect this collateral change.
