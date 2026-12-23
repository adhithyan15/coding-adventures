## 0.1.0: ambiguity check (M2)

SafeX milestone M2 (SAFEX20 §7).

- A compile-time ambiguity check: a breadth-first search over pairs of
  readings, so the witness it reports is a shortest one, confirmed by a
  replay before it is shown.
- Under `ambiguity: reject`, compilation now refuses ambiguous patterns with
  `SFX-AMBIG-001`, `-002` or `-003`. This is a behaviour change from M1,
  which accepted them.
- A new budget, `Limits::max_ambiguity_check_steps`. Running out is "not
  analysed" (`SFX-LIM-007`) and refuses compilation.
- `ambiguity_analysis()` returns the real result. It now returns a reference,
  and `CompileError` has a new `ambiguity` field.
- Tests against brute force over generated patterns, with three broken
  checkers as negative controls.
