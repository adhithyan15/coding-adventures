---
category: Security boundaries
---

# Use an intrinsic buffer brand check instead of instanceof for untrusted byte inputs

Initial snapshot catalog input validation used buffer instanceof ArrayBuffer to
exclude shared storage. During source inspection, that was recognized as a
prototype-chain check, not a proof of the internal ordinary-buffer brand: a
caller may change the prototype of its own shared buffer. A complete valid
catalog in that storage must still be refused before parsing.

Invoke the captured native ArrayBuffer byteLength getter on the underlying
buffer and map an incompatible-receiver error to the fixed refusal. Keep the
native view/size checks before copying, and do not read caller-defined buffer,
length or iterator properties. The added harmless test owns its entire buffer
and changes no built-in prototype or host state. Intrinsic integrity remains a
separate VM assumption, and this data test is not confinement evidence.
