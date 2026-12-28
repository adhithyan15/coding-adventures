## 0.40.0 - 2026-07-11 (E6d-2b: ref<any> is a tagged i64)

E6d-2b: `llvm_type_for` now maps `ref<any>` -> `i64` (a tagged word, exactly like `ref<LispyPair>`), so a `dyn_box_int` result (a re-boxed dynamic-arithmetic value) validates and lowers on the LLVM backend. The `DYN_BUILTINS` table already routes `dyn_box_int`/`dyn_unbox_int` to `@__dyn_box_int`/`@__dyn_unbox_int`.

