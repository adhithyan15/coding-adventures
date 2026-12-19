---
category: Workspace & package metadata
---

# A Git blob hash needs the NUL-framed header bytes

While preparing a current-main source reconciliation, I calculated Git blob
IDs with a header separator encoded as the two literal bytes backslash and
`0`, not the required NUL byte. The candidate content and SHA-256 values were
right, but the reported Git blob IDs were wrong. Independent review caught the
mismatch before publication; recomputing with `bytes([0])` produced the
verified blob IDs. No repository Git state was changed.

When computing a Git blob ID from bytes, hash `b"blob " + decimal_length +
bytes([0]) + exact_content`. Keep this Git object hash distinct from a content
SHA-256. Verify the result against the source-control API before using it as a
source identity. Be especially careful when command, JSON, or language-string
escaping can turn the NUL separator into printable characters.
