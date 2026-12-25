## Unreleased — the simulated allocator records block sizes (#22958)

### Changed

- The `__twig_alloc_bytes` shim stores the block's size before the payload, as gc-core does, because `x86_64-backend` now bounds-checks `load_byte` / `store_byte` against it.

