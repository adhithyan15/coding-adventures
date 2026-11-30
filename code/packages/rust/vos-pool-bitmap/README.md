# vos-pool-bitmap

`vos-pool-bitmap` is the canonical fixed-id pool implementation for
[`vos-pool-contract`](../vos-pool-contract/README.md). Its private one-byte
bitmap records which of the eight identifiers `0..8` are free. It is a small
control component: it never accesses the resources named by those ids.

`init` makes every id available. `alloc` removes and returns the lowest
available id, or returns `Alloc::Empty` without changing an empty state. `free`
returns an allocated id, reports an already-free id as `Free::Unchanged`, and
returns `Free::OutOfRange` without changing the state for any id at least 8.

```rust
use vos_pool_bitmap::BitmapPool;
use vos_pool_contract::{Alloc, Pool};

let state = BitmapPool::init();
let (result, _state) = BitmapPool::alloc(state);
assert_eq!(result, Alloc::Id(0));
```

The library is `no_std`, forbids unsafe code, uses no allocation, and fixes the
shape at `B = 8`. Its `ghost` feature exposes the state image and wrappers used
only by the generated Warrant evidence build; do not enable that feature in a
shipped kernel.

## Evidence

The handwritten behavior tests use an independent `[bool; 8]` reference model.
The generated suite checks the VOS11 safety, lowest-id policy, and canonical
representation obligations over the fixed X1 domain, with property, fuzz, and
sabotage controls. These tests do not establish SAT, X3, a second width, or
compiled-image behavior.

Measured on 2026-11-29 with Rust 1.100.0: all 59 generated manifest entries
passed (10 exhaustive suites, 197,892 cases; 10 property suites, 40,960 cases;
10 fuzz suites, 50,000 iterations; 27 internal negctl entries; and 2 examples).
All 22 external sabotage commands generated in `BUILD` also passed. The LLVM
coverage run using cargo-tarpaulin 0.37.2 with `--release` covered 82/82 lines
in `src/lib.rs` (100%). These are source-level results for B = 8; they do not
prove the compiled image, another width, SAT, or X3 behavior.
