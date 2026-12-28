## 0.16.0 - 2026-07-24 — twig-compat alias `__twig_gc_collect_compacting` (frontend GC.compact)

- **`__twig_gc_collect_compacting()`** (new `twig_compat` alias → [`__gc_collect_compacting`]) —
  the `__twig_gc_*` linker symbol a native code generator emits for the `gc_collect_compacting`
  builtin, so a compiled program can trigger a moving/compacting collection. Mirrors
  `__twig_gc_collect_precise`. No new `unsafe` beyond the delegated call.

