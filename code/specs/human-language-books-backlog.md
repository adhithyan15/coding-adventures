# Human Languages Books completion loop

Owner: the Books loop. Program issues: #12206, #12209 and #13295.
Security queue: `human-language-books-security-backlog.md`.

## Completion contract

Every registered book must follow the program's gentle, at-most-five-minute
lesson progression through its declared C2 endpoint, teach what it scores,
support independent reading/listening/writing/speaking assessment, preserve
script and retrieval prerequisites, and produce consistent book/app artifacts.
Security, source provenance, qualified review, book-only learner evidence and
least-privilege reliable publication are separate required evidence layers.
Vocabulary/spine coverage alone is not exam readiness, and an agent's review
cannot stand in for required qualified-human evidence.

## Selection and delivery cycle

Continue the user's loop: re-read current main/open PRs and the canonical
machine completion planner; maintain one active owned PR; select a bounded
highest-priority ready item; commit its spec before code; implement and validate;
obtain the required independent security review; push and babysit current-head
CI/conflicts; enable auto-merge for a healthy reviewed head; verify merge and
clean the worktree. Log discoveries and reprioritize before the next selection.
Use track-owned source/assessment/changelog shards. Do not overwrite another
chat's work or combine an entire program into one PR.

## Priority bands

| Band | Queue | Completion evidence |
|---:|---|---|
| 0 | TeX/native-PDF/SVG read boundaries, action identities and publication integrity | The linked security queue's effective refusal controls, all-book compatibility and terminal required checks |
| 1 | Broken gates or source/artifact correctness blocking reliable work | Current-source reproduction, bounded repair, unchanged required tests and terminal platform evidence; #12732/#12554 remain real load-sensitive work |
| 2 | Missing assessment contracts and authentic task inventories | #12215/#12216/#12212; one sourced track/level tranche; no declaration mistaken for completed instruction or scored mocks |
| 3 | Taught-before-scored instruction, qualified-review prerequisites and complete mocks | #18128/#18536/#17080 and their consumers, followed by the planner's current earliest ready item; protected material remains confidential |
| 4 | Annotation and retrieval debt | #13247/#13262/#13263 and exact mature windows from #12798/#13031/#12992/#13063/#13071/#13103; reviewed content and observable learner activity, never metadata-only credit |
| 5 | Remaining track progression through C2 | Select one track/chapter/skill tranche from the refreshed machine planner; preserve all early-ramp and assessment gates |
| 6 | Qualified calibration/book-only learner evidence and final publication | Prepare evidence packets and track external requirements (#12214/#13459/#13463/#13615/#18236/#18521/#18591/#19335); continue independent implementation while qualified people are needed |

Publication is validated after relevant tranches, not postponed until every
track is C2-complete. The table is a dependency-aware queue, not permission to
skip a prerequisite merely because its band is lower.

## Reconciliation baseline

The 2026-11-29 source audit found 63,268 lessons and 23 schema-v2 tracks with
zero script-closure violations. The old alphabet migrations must therefore be
reconciled against their remaining retrieval acceptance instead of repeated.
Thirty Marathi and 72 Punjabi script atoms still miss review windows.

There are 5,753 lessons without complete reviewed budget declarations: Spanish
3,079, Indic south/east 2,314 and Chinese/Japanese 360. Arabic, Tamil, Kannada,
Telugu and Italian lack assessment contracts; Italian also needs #17686's
external-CILS/precursor reconciliation. These are measurement snapshots, not
permanent pins: rerun them before selecting the relevant work.

## Active item and delivery ledger

Reconciled against GitHub and main on 2026-12-02 (Pacific):

- **Delivered:** BS01 TeX input policy and the bidi/layout prerequisite
  (#12753/#20410) merged in #20401 as `97d8b2a236ab4b1e19d6d7cdc68de83b2c048491`.
  The reviewed final head `5e45cdbc11f0ebd9e3313817835afd12da74989f` has a successful
  check rollup (11 success, 25 skipped). The issue checklists still need to be
  reconciled to the delivered scope; do not implement that same repair again.
- **Next P0:** native-reader isolation #20405. Its BS01 merge prerequisite is
  now satisfied. The issue records prepared unpublished implementation and
  local all-book/figure acceptance; inspect and reuse that work before
  starting another implementation. TeX input policy does not complete the
  native toolchain's filesystem boundary.
- **Delivered performance slice:** #20447 merged as
  `63f2c00cd1a98e8533e7f84c1410daa4f0121566`, avoiding unused narration
  rendering and retained corpus ASTs. Its final head also has a successful
  check rollup (11 success, 25 skipped). Re-measure the remaining platform
  timing acceptance in #12732/#12554 instead of repeating this optimization.

These deliveries do not establish broader curriculum attainment, qualified
language review or book-only learner effectiveness. The remaining security
queue and exact current planner still govern subsequent selection.
