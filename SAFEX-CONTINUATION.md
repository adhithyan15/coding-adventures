# SafeX continuation checkpoint

This is a fixed handoff snapshot anchored at main
`e839d849118437ba45b9c0d3f66885127b6a2be8`. Read the current repository
instructions before resuming. Track subsequent backlog changes in GitHub issues.

## Resume objective

Continue the CPU implementation and parity work for SafeX, Pomsky and Rosie,
and land small, independently reviewed slices as CI permits. Preserve checked
VM construction, whole-composition/source/IR budgets, typed failures and every
mandatory accounting check. Keep the VM target-independent. CPU execution and
semantic parity come first; CPU SIMD and GPU execution are later work.

The user authorized continued implementation, subagents/Astra, reviewed branch
publication and disk cleanup. There is no fixed performance target. There is
no approval to bypass repository gates, publish private experimental artifacts,
or treat an untested source checkpoint as qualified.

Suggested prompt for the next agent:

> Read AGENTS.md, CLAUDE.md, current CI-S19 and this checkpoint. First finish
> safe disk cleanup if needed. Then integrate one published SafeX slice at a
> time with current main, run its affected qualification, obtain exact-head
> independent review, and use the repository release coordinator. Keep receipt
> specialization on hold. Preserve safety and composition budgets. Use
> subagents for independent reviews and profiling. Do not require repeated
> user nudges while useful authorized work is available.

## Completed CPU slices

The following smaller PRs have merged:

- Pomsky: [ASCII sets #24078](https://github.com/adhithyan15/coding-adventures/pull/24078)
  and [fixed-width choices #24088](https://github.com/adhithyan15/coding-adventures/pull/24088).
  Consult the package qualification documents for its earlier literal profile.
- Rosie: [CPU literals #24076](https://github.com/adhithyan15/coding-adventures/pull/24076),
  [ASCII classes #24087](https://github.com/adhithyan15/coding-adventures/pull/24087)
  and [fixed-width choices #24100](https://github.com/adhithyan15/coding-adventures/pull/24100).
- VM: [disabled-memo eligibility work #24102](https://github.com/adhithyan15/coding-adventures/pull/24102),
  [window-map omission #24109](https://github.com/adhithyan15/coding-adventures/pull/24109),
  [deferred scalar peek #24119](https://github.com/adhithyan15/coding-adventures/pull/24119)
  and [streaming trie pricing #24122](https://github.com/adhithyan15/coding-adventures/pull/24122).

For #24122 the expected reviewed head was
`827958f390778fd904257831431a8300220e4fc2`; the actual squash was
`8eb39ee7b9b46fa94693a404d442cb913037bc13`. All 41 checks completed with
12 successes and 29 skips, including both Kiln pilots and the required CI and
Books gates. The canonical squash application was verified. Its worktree was
retired after source and history preservation.

## Published work to pick up separately

These are separate checkpoints, not changes merged together by this handoff.
Use immutable commit links to inspect them, then fetch and verify the named
branches before working. A later branch move requires fresh review.

### Borrow the VM across a reference scan

Branch: `lab/safex-borrow-vm-711f0a11-73d8-40ab-80ef-dff0fb171c85`.
[Checkpoint 1f413033](https://github.com/adhithyan15/coding-adventures/commit/1f4130335965b19a00bb5bf68a1d5b206f60c3d9).

Keep the constructor result alive and borrow its VM for the call rather than
extracting its payload. The earlier qualified source passed 580 VM cases
across configurations, with 14 ignored occurrences, plus Pomsky 57 and Rosie 48.
Read `BORROW-SCAN-QUALIFICATION.md` at that checkpoint for the precise source
and coverage limits. Compiler-only inspection removed a 552-byte success move
and reduced one scan frame from 1,336 to 792 bytes. No measured speedup follows.

Next: integrate actual current main, preserve both sides of documentation
changes, rerun affected qualification and review the exact resulting head.
Do not relabel the older qualification as a new combined-source result.

### Pomsky positive exact-count literal profile

Branch: `warehouse/safex-pomsky-exact-12a76413-02df-406b-9b5d-6acc849a9447`.
[Checkpoint 7eaf0bbf](https://github.com/adhithyan15/coding-adventures/commit/7eaf0bbf5f2bfddc1c40c561ee417551f7b4579a).

**Uncompiled and unexecuted source checkpoint; not Ready.** This opt-in profile
accepts one nonempty printable-ASCII quoted body with a canonical exact count
from 1 through 256. It uses the shared language tools and canonical grammar,
independent stage budgets, Literal-plus-Repeat IR and mandatory full-candidate
checked construction. Earlier profiles and defaults are unchanged.

The authored reference fixture has 48 sources, 282 source/text pairs and 846
scope cells. The official compiler accepted 43 sources; 36 are eligible for
this profile, seven accepted sources are deliberately excluded, and five were
refused upstream. A separate reference interpreter and independent model were
audited. These observations do not establish executed SafeX frontend parity.

Next qualification order:

1. Integrate current main and check the actual tool/API/dependency identities.
2. Compile the opt-in implementation and fix actual failures before making
   any test-pass claim. Seventeen added tests remain unrun at this checkpoint.
3. Complete generated token/parser projections and byte-regeneration equality
   checks. Use generated constructors in the ordinary parsing path if adding
   those modules; merely adding unused projections can fail strict linting.
   Use the existing grammar-tools application, not a handwritten recognizer.
4. Run focused stage/budget/storage-refusal and complete fixture checks, adding
   the missing negative controls and reported resource-prefix checks.
5. Run leaf and affected BUILD/test suites, formatting, lint, repository
   policies and source-bound coverage. Review the exact final head before release.

Keep malformed source diagnostics distinct from internal-stage refusals. All
budget admission must precede the work or storage request it authorizes. A
read-only parsed fragment is not a prechecked composition certificate.

### Empty look-scratch selector

Branch: `warehouse/safex-empty-look-c096bb92-0b08-405c-ba86-028183b0eacd`.
[Checkpoint 163e240c](https://github.com/adhithyan15/coding-adventures/commit/163e240c7f99eb21b562aaad8b9a859e361841d7).

**Uncompiled, unexecuted and unqualified.** A small selector returns default
scratch for an empty look table; the original fallible reservation body is in
a private helper. Five added controls cover constructor parity, both look
directions, refusal/reuse, line boundaries, longest-window storage and resource
priority. No allocation or logical charge is removed. The helper may add call,
frame or spill overhead on context-positive paths. Falsify the supposed codegen
benefit and measure both sides before promoting this experiment.

## Receipt specialization remains on hold

Branch: `warehouse/safex-report-specialization-99320c85-3782-4daa-a3a4-899e21487dd9`.
[Held head fcaec188](https://github.com/adhithyan15/coding-adventures/commit/fcaec18898fa535a438cc851ff638360c665513f).
Measured implementation: `f156f627a8466fe034bd93b9d6d5dc7e42024af8`.

**HOLD: do not ship or mark Ready.** The experiment specializes optional,
unreturned execution metadata while retaining mandatory accounting. A retained
data audit covered 35,616 timing rows and 1,272 paired cells across five separate
historical datasets. For the production-source experiment, 23 of 80 scalar
unreported cell medians were slower; seven had both candidate process medians
above both controls. This is a descriptive comparison, not a significance test.
Reported paths also shifted, controls drifted substantially, and linked text
grew by 3,644 bytes. The evidence does not establish stable benefit or causality.

Do not pool these datasets or normalize away unfavorable controls. None of these
receipt/cache pairs timed compilation. Singleton-view compilation experiments,
the VM-borrow change and allocation-reuse experiments are separate. An old
physical checkout name is not a reliable experiment identity.

If reopening the receipt question, start from a newly qualified current baseline,
compare identical APIs and inputs, include ordinary/reported/Reference controls
and same-binary controls, and retain the full grid and all adverse outcomes.

## Next profiling and Rosie research

Historical instruction profiles identify repeated Reference buffer allocation
as a stronger lead: all five audited control cases had four allocations and
four frees per added query. In one tiny early-miss case, reservation and cleanup
accounted for 700 of 2,038 guest instructions, including an earlier flat grouping
of 620. Those counts overlap and must not be added. In a long-hit case the
corresponding fraction was 2,526 of 381,795. These are historical instruction
observations, not current-main measurements or wall-time speedups.

A proposed caller-owned Reference session is not implemented. Start narrowly
with immutable-pattern-bound, mutable local WholeText Boolean execution, no
hidden global/TLS cache, an explicit tracked-capacity cap and zero-retention
default. Keep complete per-query admission, workspace and logical accounting.
Retain buffers only after success; discard on errors or unwind. The examined
take-and-drain pattern can exit before restoring a vector, so unconditional
return-to-cache is unsafe. Warm reuse necessarily changes physical allocation
failure opportunities; document that separately. Test cold, warm and no-retention
calls, reset/failure paths, exact budgets, capacity overflow and long inputs.

For the next Rosie repetition slice, inspect the pinned upstream identity already
recorded by the frontend. Source research supports bare doublequoted literal
exact repetition; grouping can introduce token boundaries. Do not assume a
grouped pattern is equivalent, that spaced suffixes are accepted, or that host
search/whole-text adapters reproduce every native Rosie API. Collect bounded
upstream observations before implementing or claiming broader support.

## Environment, evidence and release discipline

The original workspace was paused for a Codex update. Safe incremental-cache
cleanup reclaimed approximately 3.71 GB and left approximately 5.37 GB free.
Sources, measured executables, raw profiles and reference data were retained.
These numbers describe that workspace only: inspect the current machine.

Read current CI-S19 disk rules before builds. No below-watermark exception was
granted. Publishing and cleanup permission do not authorize a build exception.
Inventory active processes and working-tree edits before cleanup. Remove
regenerable caches first; preserve recorded artifacts or verify recoverable
copies before removing originals. Never blanket-delete targets, reset edits,
delete unmerged branches, or relabel historical evidence after moving files.

Private raw captures, local archives and operational runners are not included
in this document. If they are unavailable, request an authorized transfer or
collect fresh evidence from the public source. Never treat aggregate historical
numbers here as a substitute for source-bound raw measurements or qualification.

Every warehouse push requires current exact-head independent review and the
repository's history, author, secret/private and workflow-trigger gates. Do not
amend pushed commits, bypass checks, cancel CI, or change credentials to force
publication. New PRs use the coordinator on
[issue #23732](https://github.com/adhithyan15/coding-adventures/issues/23732)
after current-main integration, restacking if needed and full preflight.
Only source-qualified, reviewed slices enter the release queue.

Older qualified snapshots recorded unresolved baseline capability-analysis
findings and dependency-analysis gaps. They were not waived or converted into
a clean capability/sandbox certificate. Rerun the required current checks.

## Zenodo and first-paper scope

A clearly labeled work-in-progress snapshot and serious paper outline are
reasonable next artifacts; a finished empirical submission needs the remaining
evaluation. Focus a first paper on the constrained compositional language,
checked VM separation, admitted foreign frontends, specific eliminated bug
classes and CPU tradeoffs. A developer survey is unnecessary if empirical
usability/readability claims are omitted. SIMD and GPU can remain future work.

Before a release artifact or paper submission, finish source-qualified parity,
stable controlled performance comparisons, representative task-coverage and
bug-class evidence, licenses/provenance and clean-machine reproducibility.
Do not claim 90% task coverage, universal engine-speed parity, validated bug
percentages, actual SIMD/GPU execution, or novel invention of established
maximal-munch/memoization techniques without appropriate evidence and prior art.
No Zenodo upload is authorized merely by publishing this continuation branch.
