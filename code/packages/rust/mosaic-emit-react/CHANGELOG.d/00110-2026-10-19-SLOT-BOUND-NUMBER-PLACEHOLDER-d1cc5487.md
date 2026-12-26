## 2026-10-19 (slot-bound number placeholder)

- **`HostNumberInput ( placeholder : slot: x )` reaches the field (EM-14).** The number field read `placeholder` with a string-literal-only lookup, so `mosaic-pkg-toolkit`'s `NumberInput` emitted no placeholder at all, and the degradation report said nothing. It now uses `push_text_field_placeholder`, as `HostInput` does: a literal is `placeholder="..."`, a slot is `placeholder={x}`, and a `For` binding or expression passes through. A name that is not a JavaScript identifier is an `UnsafeSlotName` error.

