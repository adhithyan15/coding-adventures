---
category: Testing & coverage
---

# A semantic dropped-arm control must omit its subtree before lowering

The first owned Pomsky choice fault removed a child link after lowering every
arm. The checked VM correctly refused the resulting unreachable nodes, so the
test never reached its intended missing-language witness. Keep that structural
refusal intact. For a semantic fault, remove the owned arm before lowering its
subtree, retain conservative original admission counts, then compare against
an independently authored input that only the missing arm accepts. Malformed
IR and wrong-language controls test different boundaries.

