## Unreleased — every memory access out of range is a typed trap (#22978, #23055)

### Fixed

- `load_mem` / `store_mem` address one memory of 65,536 bytes
  (`dispatch::FLAT_MEMORY_BYTES`, LANG83 A2). An address outside it traps
  `Trap.Bounds`; it used to read `0` or write a new map entry.
- `alloc_bytes` allocates a distinct, zeroed buffer of the requested length
  (it returned `0`, so all buffers aliased each other and flat memory).
  `load_byte` / `store_byte` check the buffer's length (`Trap.Bounds`), a null
  handle (`Trap.Null`) and an unknown handle (type error). A negative length
  traps `Trap.Bounds`.
- `array_get` / `array_set`, a negative `alloc_array` length, and
  `field_load` / `field_store` index errors raise `Trap.Bounds` instead of a
  `Custom` string.
- A non-integer address, buffer index, register index (`load_reg` /
  `store_reg`) or stored byte is a type error instead of becoming `0`. A `Bool`
  is not an address, index or length either; a stored byte may still be one.
- The byte-buffer caps raise the new `VMError::HeapLimitExceeded`.
- On 32-bit targets a huge array index or length is no longer truncated.

### Changed

- `DispatchCtx` has a new field, `buffers: &mut ByteBuffers`. Buffers are never
  freed; their number is capped by `max_memory_entries` and their total size by
  `max_gc_heap_bytes`.
