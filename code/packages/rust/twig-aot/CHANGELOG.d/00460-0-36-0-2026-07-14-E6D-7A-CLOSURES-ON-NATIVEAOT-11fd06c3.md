## 0.36.0 - 2026-07-14 (E6d-7a: closures on NativeAot)

`prepare_module_for_aot` now runs `lower_closures_to_heap` before `lower_heap_builtins_runtime` — NativeAot had no closure model (it `BackendRefused` `alloc_closure`/`call_closure`). A Twig `((lambda (x) (+ x 1)) 41)` now compiles + runs to exit 42 natively. A no-op for a closure-free module.

