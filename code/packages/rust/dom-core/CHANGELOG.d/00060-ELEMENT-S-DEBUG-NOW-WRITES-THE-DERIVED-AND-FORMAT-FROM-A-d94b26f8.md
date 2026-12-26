- `Element`'s `Debug` now writes the derived `{:?}` and `{:#?}` format from a
  heap stack instead of recursing to `MAX_DEBUG_DEPTH`, with byte-identical
  output. `Clone` and `==` work on leaf structs directly, so no `Element` impl
  calls back into `Node`'s derived impls (VER15a rust.cwe-674).
