## 0.30.0 - 2026-07-21 — V1_BUILTINS: GC collection + observability (AOT00-T1 increment C)

Four `call_builtin` entries the native GC-stress differential drives, resolving to the
`__twig_gc_*` aliases in gc-core-capi: `gc_collect` (forced conservative full collect,
void), `gc_collect_precise` (precise-roots frame walk, returns freed count),
`gc_live_bytes` (live payload bytes), and `gc_stackmap_count` (registered-function
count). No new lowering — the generic `call_builtin` marshaller emits the `BL`.

