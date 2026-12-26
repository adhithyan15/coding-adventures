---
category: Security boundaries
---

# Check archive entry names after decoding, because Node's ascii decoding turns byte 0xAE into a dot

`buf.toString("ascii")` does not reject bytes above 0x7F. It clears the high
bit, so the bytes `AE AE AF` decode to `../` and `80` decodes to NUL. A check
that searches the raw header bytes for `..`, `/` or NUL therefore passes a name
that becomes a traversal once decoded (found in the unix-tools `tar`, #23042).

Validate the exact string that will be handed to the filesystem, after all
decoding, stripping and rewriting. Test with high-bit bytes as well as with the
plain characters.
