# B+ tree leaf upsert

`Upsert` fully decodes one leaf, replaces an exact key or inserts it at its unsigned byte-order position, then re-encodes at the original width. The existing next-leaf link and key order are preserved.

Accepted output is detached from the original page, key, and value inputs. Any decode or capacity refusal returns nil output.

Run `sh BUILD` from this directory.
