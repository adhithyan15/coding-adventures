---
category: Security boundaries
---

# Refuse double-leading-slash anchors before lexical path isolation checks

KILN09's native path gate checked absolute paths and POSIX normalization, then
used lexical parent comparisons to keep its fresh session outside the checkout.
`Path` and `posixpath.normpath` preserve exactly two leading slashes, while Linux
resolves `//workspace/...` to the same inode as `/workspace/...`. The differing
lexical anchors bypassed that exclusion even though the OS location was equal.

For this selected Linux profile, require the sole accepted anchor `/` for both
candidate and checkout roots before any host access. Refuse aliases rather than
normalizing them into another spelling. Test a double-slash output inside an
owned fake checkout, a directory alias and an aliased checkout root; require
refusal before open/mkdir and verify no session was created.
