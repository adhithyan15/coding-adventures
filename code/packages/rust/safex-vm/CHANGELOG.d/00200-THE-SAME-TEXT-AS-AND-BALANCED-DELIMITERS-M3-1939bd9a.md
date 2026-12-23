### `the same text as`, and balanced delimiters (M3)

- Added `NodeKind::SameText` (`Ir::same_text`): consume exactly what an
  earlier capture recorded. Restrictions and diagnostics follow SAFEX20 §7.3:
  `SFX-IR-005`, `SFX-IR-007`, `SFX-PRIM-003`, `SFX-PRIM-005`, `SFX-PRIM-006`,
  `SFX-PRIM-008`, and `SFX-LIM-007` when the copy-approximation of the
  ambiguity check finds two results. Only `matches` and `find` are allowed.
- Added `NodeKind::Nested` (`Ir::nested`): one-character delimiters to a
  bounded depth, expanded by a loop into ordinary instructions.
- New limits `max_same_text_length` (1024) and `max_nesting_depth_match`
  (64). New error `MatchError::Invariant` (`SFX-INT-001`).
- The VM keys a thread at a comparison by its instruction and progress, not by
  its captures, so the step bound stays `P x (N + 1)`. SAFEX21 §5.2 gives the
  argument. It is not proved.
- A program holding a comparison runs without the memo of dead states.
- Tests: `tests/equality.rs` and `tests/nested.rs` (exhaustive matcher,
  brute-force ambiguity differential, `regex`, and an ignored PCRE2
  differential), hostile cases, and both features in the fuzz targets.
