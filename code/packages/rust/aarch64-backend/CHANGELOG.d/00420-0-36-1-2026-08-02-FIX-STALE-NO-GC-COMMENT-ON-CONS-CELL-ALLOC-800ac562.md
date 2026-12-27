## 0.36.1 - 2026-08-02 - fix stale "no GC" comment on cons-cell allocation

The comment block introducing the heap-cons-cell lowering still described
the pre-AOT00 allocator (`__twig_alloc_bytes`, "V1 leaks... no GC"), even
though the `alloc` op it sits directly above has allocated cons cells
through the GC-managed, movable `__twig_gc_alloc_pair` path since 0.34.0.
No behavior change — corrects the comment to match the code.

