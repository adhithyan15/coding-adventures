---
category: Swift
---

# Swift String equality is not a byte-exact preservation check

Swift `String` equality uses canonical equivalence. A precomposed `é` and the
two-scalar sequence `e` plus combining acute can compare equal while their
UTF-8 byte sequences differ. A test that compares those strings with `==`
therefore cannot prove that a parser preserved the caller's original scalar
sequence or its UTF-8 encoding.

When a Swift API promises that text is passed through without normalization,
compare `Array(value.utf8)` (or the scalar values) against the expected original
sequence. Keep normalization limited to the transformations the profile
explicitly specifies, such as CRLF-to-LF. Use ordinary `String` equality only
when canonical-equivalent text is acceptable for the behavior being tested.
