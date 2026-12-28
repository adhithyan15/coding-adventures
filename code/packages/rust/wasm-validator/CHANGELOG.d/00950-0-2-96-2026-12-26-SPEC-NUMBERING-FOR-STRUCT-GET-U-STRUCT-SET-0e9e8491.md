## [0.2.96] - 2026-12-26 - spec numbering for `struct.get_u`/`struct.set`, and the packed-field rule for `struct.get_sx`

- The `0xFB` arm now treats `0x04` as `struct.get_u` and `0x05` as
  `struct.set`, matching the GC proposal. They used to be swapped, in step with
  this repo's encoders, which hid the error from every in-repo test while V8
  rejected the emitted modules.
- New check, from the spec rule for `struct.get_sx? x y`: the sign suffix is
  present exactly when field `y` is packed. `struct.get_s`/`struct.get_u` on a
  non-packed field and a plain `struct.get` on an `i8`/`i16` field are now
  validation errors. This is the check V8 used to find the swap, so this
  validator now also rejects a `struct.set` of a reference field that was
  mis-encoded as `0x04`. Three new tests in `tests/type_check.rs` cover it.

