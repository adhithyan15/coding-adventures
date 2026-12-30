## Preserve the logical extent of empty buffers

- Back an empty Metal buffer with one physical byte and retain a zero-length Rust view. Empty initialization and readback preserve the logical extent.
