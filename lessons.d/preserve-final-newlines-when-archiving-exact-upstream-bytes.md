---
category: Python
---

# Preserve final newlines when archiving exact upstream bytes

A text-patch transfer of an upstream JSON snapshot added a final blank line.
JSON semantics were unchanged, but its bytes no longer matched the upstream
Git blob, undermining an exact-response provenance claim. Before freezing the
source bank, fetch the raw response and compare bytes/blob identity, then retain
that exact response and update its local digest metadata. Use text-patch tools
for authored text, not as an assumed byte-preserving download mechanism.
