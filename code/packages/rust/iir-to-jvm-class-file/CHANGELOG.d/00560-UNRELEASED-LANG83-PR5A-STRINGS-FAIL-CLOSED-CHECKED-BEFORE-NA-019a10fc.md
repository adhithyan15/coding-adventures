## Unreleased — LANG83 PR5a — strings fail closed, checked before narrowing

- `str_index` and `str_slice` check their bounds on the full `long` operands (`lcmp` guards) **before** the `l2i` that `charAt` / `substring` need, and a failing guard runs the 17-byte LANG83 trap sequence with `Trap.Bounds` (flush `System.out`, throw `RuntimeException("Trap.Bounds")`). Before, the index was narrowed first, so `str_index s, 2^32 + 1` silently read `s[1]`, and an out-of-range index threw `StringIndexOutOfBoundsException` with no flush and no kind.
- `str_concat` compares `long(a.length()) + long(b.length())` with the module's string ceiling (`IIRModule::str_ceiling`, an `ldc2_w` constant) and raises `Trap.Overflow` past it, before `concat` builds anything.
- New `tests/lang83_pr5a.rs` pins the guards, their kinds, their order relative to `l2i`, and the ceiling constant. `lang-aot`'s `op_conformance` runs the cases on a real `java` with the verifier on.

