## Unreleased

- Added typed CIR move lowering for scalar and full-width values. Dead moves
  retain their source location, while live wide sources gain a stable spill
  home before the pair copy. Nib `let` bindings can now flow through direct
  module calls and execute in the simulator.
- Added caller-save handling around direct module calls. Register-resident
  scalar and pair values that remain live after a `jal` now round-trip through
  reserved caller-frame slots, while values already spilled stay in place.
  Direct and Nib source-to-simulator fixtures cover live scalar values, and a
  direct fixture covers a live wide pair.
- Added signature-aware direct-call argument lowering. Module calls stage
  scalar and `i64`/`u64` pair values in the caller frame before loading
  `a0` through `a7`, so ABI-register moves cannot overwrite a later argument.
  Narrow CIR operations may consume the low word of an ABI-normalized wide
  parameter, enabling Nib functions such as `add(left: u8, right: u8)` to run
  end to end in the simulator.
- Added module-local direct-call linking for zero-argument CIR calls.
  `compile_module` puts the entry function at address zero, patches `jal`
  targets after layout, and saves `ra` in every caller frame. `lang-aot` now
  emits one linked RV32I image rather than concatenating independent functions.
- Reworked mixed-width temporary allocation around three non-overlapping RV32
  register-pair slots. Scalars and full-width values can now interleave without
  constructing overlapping pairs; dead occupants are reclaimed and live scalar
  or pair values spill through the existing frame/reload paths. Added a direct
  simulator test that keeps interleaved scalar and 64-bit values live under
  register pressure.
- Added aligned stack spilling and pair-aware reloads for live 64-bit values in
  wide arithmetic and bitwise lowering, with a simulator fixture that exceeds
  the three-pair register pool.
- Added pair-spill reloads for wide shifts, including a parameterized simulator
  fixture that shifts a stack-resident full-width value.
- Added dedicated pair-spill reloads for signed and unsigned restoring division,
  with simulator coverage for stack-resident dividends and divisors.
- Added pair-spill reloads for wide comparisons and reserved a scalar register
  for mixed-width pressure when all pair temporaries are live.
- Added mixed-width pair allocation: a wide destination can spill live scalar
  words that occupy one of the three pair slots, then those scalars reload from
  the frame when consumed.
- Added scalar register spilling: live values evict to aligned `sp`-relative
  stack slots, reload through dedicated operand registers, and restore the
  frame on every return. The simulator fixture now executes seven live scalar
  values and returns their sum instead of failing after six temporaries.
- Added scalar RV32M `div` / `divu` / `rem` / `remu` lowering and pair-aware
  restoring `div_u64` / `mod_u64` lowering, including cross-word and
  zero-divisor simulator fixtures.
- Added signed pair `div_i64` / `mod_i64` lowering by normalizing magnitudes
  around the restoring loop, with simulator coverage for sign combinations,
  `i64::MIN / -1`, and zero divisors.
- Track remaining CIR value uses and let a wide right shift overwrite a dead
  left-hand register pair. This enables chained pair shifts within the
  six-register starter allocator; general spilling remains a later allocator
  milestone.

