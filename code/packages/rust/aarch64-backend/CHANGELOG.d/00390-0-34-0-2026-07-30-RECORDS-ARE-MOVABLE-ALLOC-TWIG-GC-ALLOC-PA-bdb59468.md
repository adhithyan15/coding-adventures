## 0.34.0 - 2026-07-30 — records are movable: `alloc` → `__twig_gc_alloc_pair`

- The default (2-word pair) **`alloc`** op — the record/union constructor cell — now lowers to
  `BL __twig_gc_alloc_pair` (the movable `{0,8}` pair allocator) instead of the kind-0 conservative
  `__twig_gc_alloc`. A Twig record's two boxed-`any` fields are thereby traced precisely and the
  cell is **relocated** under a compacting collect, on par with cons cells / closures. An explicit
  non-pair `alloc` size keeps the conservative kind-0 path (unknown layout → a precise ref-map
  would be unsound). Unit test `pair_alloc_uses_movable_pair_allocator`.

