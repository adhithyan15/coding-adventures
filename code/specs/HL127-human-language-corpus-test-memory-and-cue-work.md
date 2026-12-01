# HL127 — Keep human-language corpus checks complete while releasing derived inputs

## Status

Implemented in worktree `codex/kiln-language-data-profile`, based on
`f065f3295f`. The profile worktree at `72bbfc73` measured a
warm 63,268-lesson modality build at 8.652 seconds and 1.32 GiB peak RSS after
loading and deriving the manifest. A V8 profile attributed about 1.017 seconds
inclusive to speech rendering inside the modality cue scan. Exact-text reuse
across cue owners was simulated with two bounded LRUs and saved only about
0.06 seconds per 11.156-second instrumented manifest build; no LRU is proposed.
The focused narration, drivable-instructions, and modality-manifest tests pass
(354/354), and TypeScript build passes. A separate Vite SSR comparison loaded
the two changed production modules from pinned baseline blobs (`f065f3295f`) and
the candidate modules once each, fed both the same 63,268 parsed lessons, and
compared complete bytes:
33,317,035 manifest bytes and 86,555,859 rendered narration bytes were equal.
Single-order timings were 10.933s baseline / 9.429s candidate for the manifest
and 27.085s / 23.571s for narration; these are directional only because this is
one sequential pair with JIT and order effects. The unreadable-inventory
fixture candidate was rejected: the full planner's assertions require complete
canonical lessons and curriculum membership, so the existing inventory-only
fixture changes the rendered summary and cannot preserve the assertion contract
without copying the full corpus inputs.

The cold full coverage run passed at the frozen implementation commit with
Node v22.23.5 and Python 3.13.17. The task-local lesson and narration cache
directories were absent before Vitest global setup. The command was
`vitest run --coverage` with default and JSON reporters added to capture the
result; assertions and the coverage threshold were unchanged. It passed 254/254
test files, with 4,608 passed, 1 skipped, and zero failed. Line coverage was
91.95% (11,549/12,560) against the unchanged 85% threshold. The in-process
subprocess timer recorded 1,375.923 seconds; Vitest reported 1,373.89 seconds.
The earlier cold control failed one modality hook at 1,356.933 seconds, so this
is evidence of a complete local pass, not a wall-time speedup or a sub-ten-minute
build. Hosted CI remains pending.

## Contract

The change preserves all lesson inputs, all corpus assertions, the narration
renderer, and the existing budgets. It has two independent optimizations:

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
- Focused raw-cue and modality tests and the package's complete 254-file coverage
  command pass with the existing 85% threshold and all test budgets.
- Report phase timings and memory accurately. A focused pass or isolated profile
  is not evidence that the full-suite timeout has been fixed.

## Rejected fixture candidate

The unreadable-inventory test was briefly pointed at the inventory-only fixture.
It correctly reached the refusal but rendered `0 tracks`, failing unchanged
assertions that count current curriculum output. `runCompletionPlan` loads every
lesson and curriculum; membership-owner validation requires exact identity
agreement with each track's real lesson filenames. Copying those canonical
inputs would recreate the full corpus dependency, so the test remains on the
shared full-corpus fixture. Its assertions and neighboring cases are unchanged.
