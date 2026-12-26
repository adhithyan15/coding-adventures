## Unreleased — LANG83 PR7f-1 — the dynamic-value primitives, under neutral names

- `runtime/dynval_runtime.c`: `__dyn_cons` / `__dyn_car` / `__dyn_cdr` / `__dyn_pair_p` / `__dyn_null_p` / `__dyn_make_symbol` are renamed `__dyn_pair_new` / `__dyn_pair_first` / `__dyn_pair_rest` / `__dyn_is_pair` / `__dyn_is_nil` / `__dyn_symbol` (LANG83 PR7f's registry names, which the native backends map to `__` + name). New `int64_t __dyn_tag(uint64_t)`: the value's three-bit tag.
- `dynval_runtime_golden`: new `c_tag_of_every_kind_matches_rust` pins `__dyn_tag` against `dynval-runtime`'s tag constants for an integer, nil, a symbol, `#f`, `#t` and a pair; the symbol tests are `c_symbol_*`.

