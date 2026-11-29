# HL127 — Keep human-language corpus checks complete while releasing derived inputs

## Status

Proposed bounded implementation. The profile worktree at `72bbfc73` measured a
warm 63,268-lesson modality build at 8.652 seconds and 1.32 GiB peak RSS after
loading and deriving the manifest. A V8 profile attributed about 1.017 seconds
inclusive to speech rendering inside the modality cue scan. Exact-text reuse
across cue owners was simulated with two bounded LRUs and saved only about
0.06 seconds per 11.156-second instrumented manifest build; no LRU is proposed.
The full Vitest coverage command has not yet completed successfully on this
worktree, so no suite-speedup claim is established.

## Contract

The change preserves all lesson inputs, all corpus assertions, the narration
renderer, and the existing budgets. It has three independent optimizations:

1. `drivable-instructions.ts` may consume raw parsed delivery cues when it needs
   only a cue's kind, action, authored source, or raw content. This path shares
   the same bracket scanner, escape handling, nested-bracket boundary, wrapped
   line normalization, and source spelling as the public narration splitter.
   It must not call speech rendering or parse the same authored cue a second
   time. Public narration APIs and their results remain unchanged.
2. `tests/modality-manifest.test.ts` still parses every real lesson and builds
   the complete fresh manifest. Afterward, it may retain only the source facts
   read by later assertions (`lessonId`, `language`, and `type`) and release the
   parsed AST references before the independent committed-manifest reload.
   The freshly built and independently read committed manifests remain separate
   complete values; no owner, lesson, track, or comparison is skipped.
3. The unreadable-inventory refusal in `tests/plan-cli.test.ts` may use the
   existing inventory-only corpus fixture if every existing assertion still
   passes. The separate clean full-corpus plan and pruned-versus-committed
   equivalence checks remain unchanged. This is a schema-refusal fixture choice,
   not a relaxation of lesson-coverage behavior.

No persistent or process-wide cache is added. The measured LRU simulation is
not sufficient justification for one. Do not change test/hook timeouts, worker
counts, coverage thresholds, corpus contents, or assertions.

## Acceptance

- Raw cue analysis and the public narration splitter agree on recognized cue
  boundaries, normalized source, and preserved escaped/nested bracket cases;
  existing narration golden outputs remain byte-identical.
- Modality derivation retains all 63,268 source lessons, and independently
  generated and committed manifests remain equal under the existing complete
  checks.
- The unreadable French A1 inventory refusal keeps every current diagnostic and
  output assertion on the inventory-only fixture; the clean-corpus and
  equivalence tests keep their full source inputs.
- Focused raw-cue, modality, and plan-CLI tests pass; then the package's complete
  coverage command passes with its existing 85% threshold and all test budgets.
- Report phase timings and memory accurately. A focused pass or isolated profile
  is not evidence that the full-suite timeout has been fixed.
