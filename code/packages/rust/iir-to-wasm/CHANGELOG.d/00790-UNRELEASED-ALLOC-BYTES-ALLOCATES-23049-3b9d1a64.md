## Unreleased — `alloc_bytes` allocates (#23049)

- `alloc_bytes` ignored its size, always returned address 0 and never grew
  memory. Every byte buffer aliased every other one and overlapped arrays and
  static string data, so a byte store could rewrite an array's length header.
- It now takes an `[i64 len][bytes]` block from the same bump pointer as
  `alloc_array` (the two share one emitter). A negative size traps
  `Trap.Bounds`; a size above `i64::MAX - 8`, or memory that cannot grow that
  far, ends `HeapLimitExceeded`.
- `load_byte` / `store_byte` address the bytes after the 8-byte header.
- `load_byte` / `store_byte` had no bounds check, and narrowed the index to
  `i32` first, so `2^32 + k` reached byte `k`. An index outside the buffer now
  traps `Trap.Bounds`. A Brainfuck pointer past the 30,000-cell tape now traps.
- **Host change:** a module with `alloc_bytes` (every Brainfuck program) now
  imports `env.__trap` and `env.__heap_limit_exceeded` (a module with only
  `load_byte`/`store_byte` imports `env.__trap`), so
  `WasmRuntime::new()` can no longer load it.
- New `tests/byte_buffer_alloc.rs`.
