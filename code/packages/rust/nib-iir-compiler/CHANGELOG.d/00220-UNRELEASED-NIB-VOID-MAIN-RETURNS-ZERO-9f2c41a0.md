## Unreleased - 2027-01-01 (nib: void `main` returns 0, #21480)

- A void `main` is now materialised as `i64` returning `0` (NIB00 N11: a void
  `main` "returns" 0 to the harness), mirroring `oct-iir-compiler`'s void
  `main`. Every `ret_void` in a void `main` becomes `const 0; ret 0`, so an
  early `return` exits 0 too, and `static` seeding still runs first. The
  native/LLVM columns read 0 instead of garbage, WASM yields an `i64` 0
  result, and JVM links (`()J` instead of `()V`). Non-void `main` and void
  non-`main` functions are unchanged.
- New unit tests: void `main` lowers to `i64` with no `ret_void` (bare and
  with a `let`), and the static-seeded variant seeds before returning.
