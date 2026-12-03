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

Current user constraint (session started 2026-12-02 Pacific): CI is backlogged.
Prepare and verify work in local worktrees. Do not push, create PRs, trigger
hosted runs or publish until the user says CI is ready again.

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
- **Prepared locally:** native-reader isolation #20405 (`73b6695085`), static
  SVG recognition (`453ac4c4c5`) and action identities (`ff2d0ba53b`, both
  #12754). The recorded unpublished `5ae42ed9` could not be recovered from
  local Git, GitHub or accessible chat metadata; the user does not know its
  location. These are fresh implementations and do not inherit that old
  branch's claimed all-book/pixel-comparison evidence. Native controls and
  corpus SVG checks pass; final-head all-book/hosted acceptance remains pending.
- **Delivered performance slice:** #20447 merged as
  `63f2c00cd1a98e8533e7f84c1410daa4f0121566`, avoiding unused narration
  rendering and retained corpus ASTs. Its final head also has a successful
  check rollup (11 success, 25 skipped). Re-measure the remaining platform
  timing acceptance in #12732/#12554 instead of repeating this optimization.

These deliveries do not establish broader curriculum attainment, qualified
language review or book-only learner effectiveness. The remaining security
queue and exact current planner still govern subsequent selection.

## Current local curriculum/tooling slices

Branch `codex/local-books-curriculum` retains separate spec/implementation
commits for future focused PRs; none is delivered merely by being listed here.

- #20448 (`928c0787aa`): human review is dispatched only for the exact
  structurally complete, teaching-eligible mock IDs. The real planner retains
  all 252 missing human-artifact slots, with seven ready human-review items
  and 18 blocked human-review portions; these are not participant counts.
- #20430 (`cc45e0771c`): both font declaration consumers share a bounded
  forward-only scanner. All 23 font/wrapper inventories retain their baseline;
  unmeasured referenced font coverage remains visible.
- #20462 (`a9840f51bc`): both script-pace policy fields are now validated and
  measured separately from glyph exposure. The one annotated Punjabi witness
  teaches three signs against the one-sign budget, explicitly as recognition.
  The 63,268-lesson corpus retains 1,791 unmeasured script/writing segments
  across all 23 tracks. Missing declarations are not empty-list credit.

Native filesystem checks currently use Linux Bubblewrap, TeX Live and Inkscape.
The missing bidi dependency was repaired for local builds with the matching
Debian Arabic package in a read-only public TeX tree. All five native policy/
layout controls now pass, as do nine isolation controls; the actual Arabic
book compiles with zero warnings. A fresh complete corpus rerun is running
locally; no all-23/final-head success is claimed. CI now explicitly checks
installed TeX package status/version and the resolved bidi package owner.
Zero-warning baselines, independent review, human evidence and publication
checks remain, with hosted execution still held for the user's CI backlog.
