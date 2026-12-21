---
category: Security boundaries
---

# Inference must load the exact installed CAS reader rather than rereading a mutable model path

The first synthetic-reader demonstration loaded arrays and a manifest from a
checkpoint path, then installed that path into CAS in a later read. A valid
checkpoint replacement between those operations could make the recorded reader
asset differ from the arrays actually used. Security review found the gap before
publication; actual earlier run identities are retained rather than rewritten.

Install once, then load inference arrays/configuration/threshold from the exact
returned CAS asset. Check dataset identity against that loaded manifest. Bind
the alias catalog bytes to the captured dataset identity before normalizing.
Mutable filesystem paths are input locations, not stable reader identities.

Keep upstream normalization recomputation distinct from generic ADJ replay:
the former checks raw output/table/algorithm; the latter checks the saved final
interpretation and native computation. Do not imply one automatically verifies
the other.
