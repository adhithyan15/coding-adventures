# coding_adventures_starlark_vm

Starlark bytecode interpreter runtime: values, built-in functions, and
results. Ports the reference `starlark-vm` crate: [StarlarkValue] (every
value that can exist during execution), [StarlarkError], all 21 built-ins
behind [callBuiltin], and [StarlarkResult]. Like the reference, this is
the runtime half only — there is no bytecode interpreter loop (the
reference crate documents `execute_starlark()` but does not implement
one), and `Op` is re-exported from `starlark-compiler` for pipeline use.

Float display is an exact port of Rust `core::fmt::Display` for `f64`
(Grisu3 shortest with the Dragon exact fallback, release semantics),
validated by a 200,600-vector differential campaign against Rust std with
zero mismatches — including shortest-tie cases where Dart's own
`toString` picks a different round-tripping last digit than Rust.

Reference-faithful divergences, all pinned by tests:

- `int()` with a radix outside 2..=36 panics in the reference (a hard
  assert in every build), so the port throws [RangeError], not a
  catchable [StarlarkError].
- `abs()` of -2^63 wraps to -2^63, matching the reference's release
  builds (debug builds panic on the overflow).
- `len()` of a string counts UTF-8 bytes, like Rust's `str::len`.
- `sorted()` is stable (decorate-with-index), like the reference.
- `-0.0` displays as `-0`, like Rust.
