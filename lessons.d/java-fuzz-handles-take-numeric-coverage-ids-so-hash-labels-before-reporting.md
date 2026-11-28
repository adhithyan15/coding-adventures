---
category: Testing & coverage
---

# Java fuzz handles take numeric coverage IDs, so hash labels before reporting

The Java fuzz binding exposes `Handle.edge(long)` only. A target that passes a
label directly fails Java compilation, even though the other language bindings
accept labels. Convert a stable label with `Handle.edgeId(label)` and report
that numeric value. This keeps labels readable at the target while using the
Java API exactly as declared.
