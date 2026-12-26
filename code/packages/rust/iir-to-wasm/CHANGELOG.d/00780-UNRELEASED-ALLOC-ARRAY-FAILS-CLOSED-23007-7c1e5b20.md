## Unreleased — `alloc_array` fails closed (#23007)

- `alloc_array` sized its block as `8 + count * elemsize` in wrapping `i64`
  arithmetic. A count such as `2^61` advanced the bump pointer by 8 bytes while
  recording `2^61` elements, so later arrays overlapped it and
  `array_get`/`array_set` reached anywhere in linear memory. Negative counts
  behaved the same way. The count is now checked first: negative traps
  `Trap.Bounds`; above `(i64::MAX - 8) / elemsize` ends `HeapLimitExceeded`.
- `$__ensure_capacity` narrowed the page delta to `memory.grow`'s `i32` without
  a check, so a block of `2^48` bytes (2^32 pages) "grew by 0" and succeeded.
  A request past 4 GiB now fails.
- New host import `env.__heap_limit_exceeded : () -> ()`, followed by
  `unreachable`. It is a budget ending, not a trap (LANG107 E7a); the host
  prints `ending: HeapLimitExceeded`.
- **Host change:** every module with an `alloc_array` now imports `env.__trap`
  and `env.__heap_limit_exceeded`, so `WasmRuntime::new()` can no longer load it.
- `dest` is assigned after the size is computed, so `n = alloc_array n` sizes
  the block from the count and not from the new handle.
- New `tests/array_alloc_bounds.rs` runs these on the in-repo runtime.
