---
category: Security boundaries
---

# A comma or byte limit does not bound memory if a reader pre-sizes a Vec or HashMap from the document's element count, and a memory test that only measures accepted documents will not see it

The hand-written HIR reader limited commas, then called `with_capacity(len)` for
the Rust target type before reading any element. A map of a million zeros was
refused only after about 564 MB had been reserved (limit claimed: 256 MB). The
memory test asserted `is_ok()` on every shape, so it never measured a refusal.

Fix: no pre-size from input counts (a constant cap still adds up across nested
lists); grow as elements are read, then `shrink_to_fit`. Measure heap on refused
documents too, failing both at the first element and at the last.
