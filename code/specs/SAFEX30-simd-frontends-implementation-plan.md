# SAFEX30: Implementation sequence for SIMD, frontends, and paper evidence

## 0. Status and purpose

Proposed delivery plan for [SAFEX26](SAFEX26-execution-plans-and-simd-compilation.md),
[SAFEX27](SAFEX27-pomsky-frontend.md), [SAFEX28](SAFEX28-rosie-frontend.md), and
[SAFEX29](SAFEX29-paper-evidence-and-corpus-study.md). This document defines stable
dependencies, interfaces and exit criteria. Mutable ownership/status belongs in
GitHub issues, not a shared Markdown task ledger. No milestone is claimed done
merely because its specification exists. Runtime work is delivered in small
reviewable PRs under CI-S19; the original aggregate PR remains a reference.

## 1. Dependency structure

```text
M0 evidence/profiles -> M1 checked plans -> M2 scalar bulk -> M3 vector bulk
                                           |                   |
M0 -> M4 Pomsky frontend -------------------+-------------------+
M0 -> M5 Rosie subset ----------------------+-------------------+
M3 -> M6 actual AOT SIMD code generation ------------------------+
M0 -> M7 corpus pilot/frame/splits -> M8 collection + evaluation -+
all qualified components -> M9 confirmatory study + artifact
```

M4/M5 need the existing VM before they need SIMD; reference-mode conformance can
be established first. M6 is required for a claim of emitted pattern-specific
SIMD code. A successful M3 alone supports a precompiled-bulk claim. M7's sample
frame, split and analysis decisions are frozen before M8/M9 results are viewed.

M1a's reference-only selection interface needs the existing VM baseline and
its committed selection contract. Dataset acquisition, frontend reference
acquisition, and the broader M0 study obligations do not block this pure-core
slice. Full plan validation, source mapping and accelerated execution remain
separate work; implementation progress is recorded in #23866.

SAFEX26 §8 adds a future GPU lowering requirement beneath the same semantic IR.
GPU SIMT is a separate target, not another CPU SIMD width. Its profile, device
interfaces, asynchronous lifecycle, per-record accounting and native evidence
require a later design/implementation work item under the umbrella issue.
It is not an exit gate for the current CPU milestones and no GPU executor is
implied by reference selection or VM instruction inspection.

### 1.1 Delivery priority: portable CPU and frontend parity first

The owner prioritizes portable CPU execution, unchanged-source frontend profiles
and regex conformance before releasing optional CPU SIMD; GPU follows those CPU
milestones. Existing experimental vector/shortcut branches may retain evidence
without being released. The dependency diagram permits this ordering; it does
not require SIMD before a frontend can run. Establish the supported semantics,
refusals and CPU baseline for SafeX/regex, Pomsky and Rosie before expanding
accelerated eligibility. Coverage means the named profile, not full upstream
compatibility. Performance targets do not replace conformance or justify a
known regression.

A later GPU handoff must bind source/artifact identities, hardware and driver,
backend/profile, commands and retained raw outputs. Compare end-to-end costs
(including submission, synchronization and any transfers) with device-only
execution. Shared/unified memory can avoid explicit transfer copies but does
not remove synchronization, dispatch or bandwidth costs. Memory-domain/lifetime
interfaces must distinguish host/shared/device ownership; no GPU implementation
or new host authority is introduced by this priority amendment.

## 2. Milestones and PR boundaries

| Milestone | Small delivery slices | Exit evidence |
|---|---|---|
| M0: Baseline and contracts | Reproduce corpus inventory/filter exclusions; bind source and binaries; close or scope safety and harness qualification gaps; pin upstream profiles/licenses and reference invocation contracts. | Reproducible provenance, complete claim obligations, no invented PASS/coverage result. |
| M1: Checked execution plans | Plan types/limits and validator; `Reference`/`Auto` selection; explain/source mapping; initially reference execution only. | Invalid/stale plans refused; optimizer exhaustion preserves admitted behavior; no frontend rewrite. |
| M2: Scalar bulk reference | K1 whole-text literal; independently K2 class repetition after its shape/charge proof; each in its own slice. | Independent finite models, full result/usage/error parity and negative controls. |
| M3: Vector bulk | Target-aware vectorizable routines; tail/Unicode/budget handling; emitted-code inspection; ablations. | Actual native execution plus disassembly, portable behavior, broad regressions reported; no speed threshold. |
| M4: Pomsky | Canonical grammar/projections and AST; P0 direct IR lowering; bounded upstream differential runner; shared-backend tests. | Pinned v0.12.0 subset contract, syntax and semantics conformance, unchanged source through reference and eligible accelerated modes. |
| M5: Rosie | Canonical grammar/projections and AST; R0 literals/sets/sequence; separate FIRST/FOLLOW eligibility checker before admitting commitment-sensitive forms. | Pinned v1.4.1 behavior, independent PEG model and official reference agreement; commitment counterexamples refused or correctly handled. |
| M6: AOT SIMD | Backend-tool inventory; narrow emitter/profile; artifact/adapter limits; native invocation review; cross-backend checks. | Per-pattern emitted vector code and execution; codegen/adapter trust boundary recorded; new patterns do not silently JIT. |
| M7: Study pilot | Dataset catalog; bounded nonexecuting extraction; provenance schema; 200-package/ecosystem pilot; final sampling/split/analysis freeze. | Extractor validation, failure accounting, licenses and grouping, no claim from a search-result convenience sample. |
| M8: Collection and evaluation | Versioned registry snapshots and sample; syntax-aware extraction; conformance/classification; benchmark harness and reproducible reports. | Complete denominators/exclusions, preserved dialect/flags/API, independent task contracts and source/input provenance. |
| M9: Paper artifact | Freeze systems and scripts; confirmatory execution; independent clean-environment reproduction; manuscript figures/claims; archive preparation. | Results support only completed properties; raw data/figures reproducible; publication itself remains a separate authorized action. |

Each runtime slice includes its spec amendment if necessary, meaningful tests,
package BUILD/fmt/Clippy and policy checks, README and sharded changelog, and
independent security review before release. Grammar changes update the existing
frontend fixture registry and generated projections. Do not introduce unused
runtime packages or broad dependency grants in a documentation-only slice.

## 3. Interfaces between work streams

- Frontends own canonical grammars, typed ASTs, supported semantics, source maps,
  and output contracts. They supply public IR and cannot choose unvalidated code.
- The VM owns admission, reference instructions, plan construction/validation,
  matching policies, logical accounting and execution.
- Native adapters own explicitly scoped host operations and ABI/target checking;
  the portable core retains its safety/dependency boundaries.
- The evaluation application owns oracle processes, files, clocks, dataset access,
  measurement, hashes and reports. Libraries do not acquire those services.
- Corpus records are external data with versioned manifests. Source packages are
  inspected, never installed/executed to discover their regexes.

M0 must bind each corpus language to an actually supported dialect/profile.
In particular, the current Rust/ECMAScript adapter is not a Python compatibility
claim. Specify and qualify a Python profile as a separate frontend amendment if
the primary unchanged-source evaluation is to include Python semantics; otherwise
report those cases as out-of-dialect or named translation experiments.

Proposed API names in the specifications are contracts to implement, not proof
that exports already exist. New upstream/tool dependencies require exact review;
the earlier language dev-dependency exception is not inherited by these crates.

## 4. Decision gates and scope control

If M2 accounting equivalence fails, fix the proof/implementation before adding
vector execution. If M3 gives only focused wins with broader regressions, retain
the evidence and narrow/disable eligibility; do not release a default regression
to satisfy a paper narrative. If AOT adds little over bulk routines, report that
result and scope the paper accordingly. No generic JIT is a prerequisite.

If a Rosie construct cannot preserve PEG commitment, refuse it or specify a new
VM capability; do not approximate it with ordinary regex branching. If frontend
syntax is recognized but semantics are unimplemented, classify that honestly.

If collection lacks a defensible population frame, report cohort-limited results.
If intended task labels lack an independent contract, report pattern acceptance
instead of task correctness. If the confirmatory group is used for tuning,
reclassify it and obtain a new group before a new confirmatory claim.

## 5. Intended paper contribution and limitations

Candidate technical contribution: frontend-independent compilation of checked
pattern computations into bulk/native SIMD execution while preserving selected
matches, captures where supported, and a logical resource contract. Novelty is
not established by this plan: compare Hyperscan, existing regex optimizers,
Rosie/Pomsky, recent formal matching work, and metered optimizing VMs. A new
eligibility/lowering/accounting method needs an explicit argument and evidence.

Companion empirical contribution: measured practical coverage and specified
failure classes excluded/bounded by the language/VM, with reproducible runtime,
memory and compilation tradeoffs. Participant recruitment is unnecessary for
these questions. The paper must not claim demonstrated readability, fewer human
mistakes, universal regex compatibility, an unmeasured 90% coverage, or universal
SIMD speedups. Research questions can change based on results, with the changes
and exploratory/confirmatory distinction reported.

## 6. Issue-based tracking

The implementation umbrella is [#23864](https://github.com/adhithyan15/coding-adventures/issues/23864).
Its child issues own mutable progress and link back to the pinned specifications:

- M0 baseline and claim obligations: [#23865](https://github.com/adhithyan15/coding-adventures/issues/23865).
- M1 checked plans: [#23866](https://github.com/adhithyan15/coding-adventures/issues/23866).
- M2/M3 scalar and vector bulk: [#23867](https://github.com/adhithyan15/coding-adventures/issues/23867).
- M4 Pomsky: [#23868](https://github.com/adhithyan15/coding-adventures/issues/23868).
- M5 Rosie: [#23869](https://github.com/adhithyan15/coding-adventures/issues/23869).
- M6 AOT SIMD emission: [#23870](https://github.com/adhithyan15/coding-adventures/issues/23870).
- M7/M8 corpus collection: [#23871](https://github.com/adhithyan15/coding-adventures/issues/23871).
- M9 confirmatory evidence/artifact: [#23872](https://github.com/adhithyan15/coding-adventures/issues/23872).

These links identify work items; this specification carries no duplicate status
or completion checklist.

## 7. Combined CPU integration checks

Before independently developed frontend and observation changes are released,
an integration laboratory may merge their exact immutable warehouse checkpoints
and run the frontend parity suites against the same checked VM. Record every
component head and the resulting tree. Include the supported SafeX snippet
composition refusals so a shared engine change cannot quietly relax them.
Report source/model/upstream agreement separately from logical resource and
receipt agreement. These are finite synthetic conformance checks, not a corpus
coverage estimate or native SIMD claim.

Keep this laboratory separate from release branches. Its merge resolutions
must preserve both real workspace members, dependency records and component
changes; a combined tree is not proof that any parent has merged. The ordinary
CI-S19 parent-first/squash-restack/review procedure still governs every small
release. No aggregate PR or speculative `ours` merge follows from a laboratory
pass. Reusable code gains no host reference runner, implicit fallback or grant.

Shared VM integration does not register foreign syntax as SafeX snippets or
PartialExpressions. Candidate IR remains inert until checked construction, and
the source language keeps its own ambiguity/capture/composition checks. Test
owned faults and global budget boundaries under the appropriate named profile;
do not infer cross-frontend composition semantics from independent parity.
