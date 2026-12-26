## 0.19.0 — 2026-06-27 — const/static expressions fold at compile time (LANG-FULL N10)

Top-level `const` and `static` initializers now accept deterministic
integer/boolean const-expressions:

```nib
const BASE: u8 = 6 * 7;
static counter: u8 = BASE + 0;
fn main() -> u8 { return counter; }
```

The compiler folds the initializer expressions before emitting function bodies.
`const` references still lower to literal `const` instructions, while folded
`static` initializers seed the shared E6 global storage at `main` entry. Calls
and non-const names remain rejected in initializer expressions.

The lang matrix proves the folded const-backed static reaches exit code `42` on
native-AOT + LLVM + WASM + JVM + CLR + VM + JIT.

