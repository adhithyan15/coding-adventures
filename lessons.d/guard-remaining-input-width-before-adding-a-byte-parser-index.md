---
category: Security boundaries
---

# Guard remaining input width before adding a byte-parser index

In the Go HTML 2.0 text decoder, a fixed entity probe used `i+5 <= len(text)`
before reading five bytes. The cursor is derived from caller input, and the
addition itself can overflow before the comparison proves the slice width.

After establishing `i < len(text)`, check `len(text)-i >= width` before
indexing `i+width-1` or advancing by `width`. The subtraction is bounded by
the string length, so the check cannot wrap. Keep every later byte access and
cursor increment inside that proven width. This also makes tag recognition's
`tagWidth <= len(source)-start` guard easy to audit.
