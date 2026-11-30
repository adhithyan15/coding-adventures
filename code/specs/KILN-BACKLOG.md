# Kiln Replacement Backlog

This is the working queue for replacing the repository's language-specific
build infrastructure with native Kiln. Kiln's destination is the complete
replacement of `BUILD`, `BUILD_windows`, the hard-coded language selectors and
resolvers, and their CI wiring. A native vertical slice is an early proof of
that direction, not completion of the replacement.

The immediate delivery target is to keep the **required pull-request checks
under 10 minutes**. Scheduled full-repository builds may take longer; queue
time is measured separately from execution time. The native replacement remains
the long-term priority. Legacy recording, trace, sandbox, and shadow-cache work
is bounded to work that directly shortens the required path, proves safe reuse,
or blocks a native migration.

## Current inventory

Evidence below is from the repository at `e005905f19dbf7ada3040e25339d60e7b8ddc40b`
(2026-11-29). Refresh counts and timings when reprioritizing.

| Area | Current state | Evidence |
|---|---|---|
| Legacy build descriptions | 6,164 tracked `BUILD` files and 4,461 tracked `BUILD_windows` files remain. | `git ls-files '*/BUILD' '*/BUILD_windows'`; these supersede the older 2026-11-11 counts in KILN00. |
| Main build path | Go `build-tool` still selects and executes package `BUILD` scripts; `ci.yml` builds and invokes it for repository builds. | `.github/workflows/ci.yml` build and platform jobs; `code/programs/go/build-tool/`. |
| Kiln executable | The CLI exposes `version`, `verify-vectors`, `legacy-plan`, `explain`, `record`, `record-merge`, and sandbox helper commands. There is no native `plan`, `build`, or `lint` command. | `code/programs/go/kiln/main.go` and its usage text. |
| Existing Kiln components | Key encoding, source/host interfaces, environment scrubbing, ledger, legacy planning, sandboxing, trace recording, and census code exist. | `code/programs/go/kiln/internal/{key,source,host,envscrub,ledger,legacy,sandbox,record,trace,traced}` and `code/kiln/legacy/`. |
| Native language | KILN01 is a detailed draft, but no BUILD-language parser/expander or language conformance corpus is implemented. The current grammar-backed parser work is for strace, not Kiln BUILD files. | KILN01 §8 describes proposed vectors at `code/specs/fixtures/kiln/lang-cases-v1.json`; the fixture does not exist. Existing key vectors implement KILN02 only. |
| Rules and tools | No native `code/kiln/rules/`, `code/kiln/TOOLS`, or `code/kiln/lint.toml` exists. | `code/kiln/` contains legacy policy files only. |
| CI integration | Required CI contains the legacy build-tool path. A dedicated `kiln-sandbox` job exercises recorder/sandbox behavior and repeats restart/signal cases; it does not plan or build repository targets natively. | `.github/workflows/ci.yml`, `kiln-sandbox` job. |
| Latency | Historical 20-run sample: initial queue wait had a 2s median and 14m31s maximum; first runner start to gate had a 10m38.5s median including internal queueing; estimated processing critical path was 10m14.5s. S14's newer baseline is run 46310182618/job 141523609328: metadata 634s, detect 98s, gate 3s; predicted 560s after moving 175s if the parallel consumer finishes within 459s. The prediction is not a hosted measurement. | Historical sample is in `/tmp/kiln-pr-latency-baseline.json`; S14's hosted result is pending in PR #20471. Keep queue delay separate. |

## Ordered work

Each item is intended to be a small, reviewable change. Dependencies are IDs in
this list. Status and PR fields are updated as work starts and merges; re-order
only with an entry in the discovery log below.

| ID | Priority / status | Work and completion checks | Depends on | Owner | PR |
|---|---|---|---|---|---|
| L0 | P0 · Done | Split repeated restart/signal stress from the required path while retaining the required single-pass sandbox, dying-thread test, parser cross-checks, capability checks, security probes, and assertion-script tests. Repeated stress remains on scheduled/manual triggers. Required Ubuntu sandbox jobs passed in 321s/343s including setup; the targeted sandbox leg fell below 10 minutes. | — | `/root/kiln_pr_latency` | [PR #20389](https://github.com/adhithyan15/coding-adventures/pull/20389) |
| S0 | P0 · In progress | Implement bounded adaptive Linux PR sharding with the Go build-tool's weighted sharder while preserving complete test coverage and unchanged Mac/Windows routing. Current-head CI and exact merge review remain pending. | L0 | `/root/kiln_native_design` + CI owner | [PR #20413](https://github.com/adhithyan15/coding-adventures/pull/20413) |
| T0 | P0 · Planned | Drive the complete required inner-loop PR path below 10 minutes, with queue delay measured separately. Completion: representative required checks complete under 10 minutes repeatedly, with per-job before/after timing and no reduced required correctness coverage. Scheduled full-repository builds can remain longer, with their own improvement work. | L0, S0, and measured follow-up changes | Kiln + CI owners | — |
| T1 | P0 · Planned | Investigate why a workflow-file change caused full fanout in CI run [46282854426](https://github.com/adhithyan15/coding-adventures/actions/runs/46282854426). Completion: record the changed paths, selector decision, and resulting package/test set; identify whether fanout is required by workflow semantics or a fixable invalidation edge; add a regression fixture and only narrow selection where the affected-work evidence is complete. | L0 | Kiln + CI owners | — |
| S11 | P0 · In progress | Add an in-memory index of BUILD roots to reduce repeated repository discovery. Paired metadata exports measured 66.389s to 59.387s (10.5%); the three index-only artifacts were identical. | L0 | Kiln implementation owner | [PR #20464](https://github.com/adhithyan15/coding-adventures/pull/20464) |
| S12 | P0 · In progress | Add a metadata-regex prefilter without changing selected package sets or exported artifacts. Paired metadata exports measured 82.2445s to 68.5225s (16.7%); three artifacts were identical for the prefilter-only comparison. | S11 | Kiln implementation owner | [PR #20466](https://github.com/adhithyan15/coding-adventures/pull/20466) |
| S14 | P0 · In progress | Move unchanged ADJ/conformance consumers into a required parallel job, retain full-tree metadata and setup, and fix direct-input triggers. Baseline run 46310182618/job 141523609328 predicts a 560s processing DAG if the consumer completes within 459s; capability-positive hosted checks and actual new-path timing are still pending. | S11, S12 | Kiln + CI owners | [PR #20471](https://github.com/adhithyan15/coding-adventures/pull/20471) |
| S15 | P0 · In progress (measurement only) | Add labeled Bash `time` records for the current-main Mac SwiftUI/Rust and Flutter iOS foreground build/test commands. Preserve argv, environment, cwd, stream payloads, exit behavior, gate order, app assertions, SDK eligibility, and queue accounting. Completion: a lightweight shell harness proves success/failure/pipefail/command-substitution behavior on local Bash and macOS Bash 3.2; successful hosted commands emit labeled timing records. Bash 3.2 may exit on a failure before printing its timer, so this change preserves errexit and does not promise a failure timing line. This PR makes no speed claim and authorizes no cache, output reuse, or gate change. | S14 | Kiln + CI owners | — |
| D0 | P3 · Paused | Defer certificate-aware dependency cutoffs until the separate Warrant proof work lands and is reviewed. Keep a future provider/consumer certificate interface as an integration point; do not implement certificate production, consume proofs for selection, or skip any package work in this Kiln queue yet. | External Warrant work | No Kiln implementation owner | — |
| C1a | P3 · Paused (external dependency) | External Warrant work: return a checked functional proof certificate for one exact query through its CNF/DRAT path; missing or invalid DRAT fails closed. This is query proof only, not source correspondence, purity, effects, runtime equivalence, or safe dependency cutoff. Revisit only after the upstream artifact lands. | External Warrant work | Warrant workstream; no Kiln ownership | — |
| C1b | P3 · Paused (future integration) | Future Kiln integration: bind a narrow provider certificate to source and typed behavioral contracts for pure bit helpers in `code/packages/typescript/game-input-frame/src/digital.ts`, using the existing TypeScript AST → trusted WIR pipeline and restricting to `u64` masks and slots 0–63. Require source re-derivation, totality, preconditions, and effect checks; changed source, contract, imports, assumptions, verifier, or profile invalidates evidence. | C1a | Unassigned after external artifact review | — |
| C1c | P3 · Paused (future integration) | Future Kiln integration: prove a consumer obligation from the provider contract using `bit_is_set(set_bit(m, i), i)`, for every provider satisfying that contract. Reordered `|` operands should preserve the proof; `|` → `&` must produce a SAT counterexample; wrong-provider or stale/forged/missing/effect/precondition/contract/tool evidence must fail closed. This can inform a proof-phase reuse interface only; it does not justify skipping build, link, runtime, reducer, or package tests. | C1a, C1b | Unassigned after external artifact review | — |
| N0 | P0 · Done | Specify the first native-language slice as a KILN05 fixture-only `kiln plan` contract. The narrow spec, explicit rejections, CLI contract, test vectors, and platform behavior were reviewed before implementation; KILN01 remains a draft. | — | `/root/kiln_native_plan` | [PR #20397](https://github.com/adhithyan15/coding-adventures/pull/20397) |
| N1 | P0 · Done | Implement the bounded deterministic planner `kiln plan --root DIR --package REL` using the shared `.tokens` / `.grammar` path. Golden input/plan/error vectors, stable output, build-before-test edge, path containment, and strict plan/worker validation are covered. This remains a structural planner, not native execution or a cache-key claim. | N0 | `/root/kiln_native_plan` | [PR #20397](https://github.com/adhithyan15/coding-adventures/pull/20397) |
| N2 | P1 · Planned (deferred until speed contract is clear) | Execute one planned action in a private, disposable work root with declared inputs/tools/outputs and scrubbed environment. Completion: a no-network build/test fixture proves isolation, output collection, failure reporting, cleanup, and platform-specific enforcement; plan and execution consume the same structural action. Start after measured required-path improvements establish where native execution will help. | N1, T0 | Kiln implementation owner (assign at kickoff) | — |
| N3 | P1 · Planned | Migrate one small, real package as a cross-platform native vertical slice; current candidate is `code/packages/go/bitset` (one of 46 similar no-requires/equal-build candidates). Completion: its native description builds/tests on Linux, macOS, and Windows; old/new behavior is compared to a preserved git revision or checked-in test fixture (do not create a native `BUILD` beside a legacy `BUILD_windows`); the chosen package runs natively in CI without weakening required checks. | N2 | Kiln implementation owner + package owner | — |
| R0 | P1 · Planned | Add the minimum reusable rule and pinned-tool description needed by the vertical slice. Define native rule loading and tool identity before migrating more packages. Completion: a second package reuses the rule without duplicating recipes; undeclared tools fail closed; no machine-specific paths or unpinned tool identities enter the plan. | N1, N3 | Kiln implementation owner | — |
| C0 | P2 · Planned | Add hybrid CI discovery: native marked packages go to Kiln, remaining packages stay on the current selector. Completion: a corpus covering native, legacy, changed dependency, and malformed marker cases has deterministic selection; no package is silently omitted or run twice; required checks remain under 10 minutes. | N1, N3 | Kiln + CI owners | — |
| H0 | P1 · Planned | Measure whether the existing Go-only shadow recorder and ledger can safely reuse unchanged legacy work on the required path. Complete only when measured savings justify the maintenance. Completion: predicted hits are checked against actual outcomes; mutation/negative tests prove misses; untrusted runs cannot publish reusable passes; native migration remains the preferred source of savings where it beats shadow reuse. | L0 | Kiln coordinator (bounded investigation) | — |
| M0 | P1 · Planned | Migrate packages in measured, dependency-aware batches and grow native rule/tool coverage. Completion per batch: cross-platform comparison passes; dependency selection agrees with the legacy graph; CI timing and failure diagnosis improve or hold; unsupported packages remain explicitly on legacy handling. | R0, C0 | Kiln + package owners | — |
| X0 | P2 · Planned | Retire legacy language hard-coding and files as native coverage and CI gates permit. Completion: all supported packages are represented natively; `BUILD_windows` and duplicated platform recipes are removed; old selectors/resolvers and obsolete CI setup are deleted; scheduled full builds and required checks both use native Kiln; rollback procedures and ownership are documented. | M0 | Kiln + CI owners | — |

## Scope boundaries

- The complete replacement is the destination: native Kiln owns parsing,
  planning, dependency discovery, execution, tool/rule semantics, cache reuse,
  and CI selection. Deleting a particular legacy path is gated on demonstrated
  replacement coverage, not on the first native package.
- The first planner is intentionally a small supported subset. It must reject
  unsupported syntax explicitly. It does not claim to implement the full KILN01
  draft, rule loading, fetch, interpolation, caching, or full-repository graph
  selection.
- Reuse of KILN02 key encoding or the existing ledger is deferred until the
  native plan has a specified canonical recipe encoding and a measured need.
  Do not imply structural-plan equality alone is a safe cache key.
- Existing trace/record/census code is not the native execution engine. Native
  execution can reuse the existing sandbox primitives where they fit: direct
  argv, staged private work roots, and isolated controls without strace. Keep
  recorder/census changes limited to required-check latency, validation
  evidence, safe reuse, or a concrete migration blocker. New trace features
  without one of those outcomes leave this queue.
- Contract-based dependency cutoffs are paused until the separate Warrant proof
  work lands and is reviewed. Preserve a provider/consumer certificate
  interface as a future integration point; keep the ordinary conservative
  dependency closure in force meanwhile.
- Any future proof integration must distinguish exact-query evidence from
  source correspondence, contract/effect evidence, and consumer obligations.
  No current bounded Boolean proof establishes whole-package equivalence or
  permits skipping build, link, runtime, reducer, or package-test work.
- The initial native slice's public contract is the architect-reviewed
  `kiln plan --root DIR --package REL` interface recorded in N1. Its precise
  package boundaries and accepted grammar remain open until N0's spec review.

## Reprioritization and discovery log

| Date | Change | Evidence / reason |
|---|---|---|
| 2026-11-29 | Started this backlog; placed required-check latency first, followed by the narrow native parser/planner slice. | User set a required PR-check target below 10 minutes and native replacement as the priority; architecture advisor supplied the initial `kiln plan` contract. |
| 2026-11-29 | Kept shadow reuse as a measured, bounded option after native planning/execution begins. | Existing Go-only selector/recording stack is present, but it is not native build support; compare measured required-path savings before expanding it. |
| 2026-11-29 | Parked contract-cutoff implementation pending separate Warrant proof work. | This Kiln workstream is focused on measured build speed now; provider/consumer proof support remains a future integration point, with no proof-based selection enabled. |
| 2026-11-29 | Split the latency work into the bounded stress-relocation PR and the overall under-10-minute required-check target. | The first PR may be complete once preserved coverage and measured savings are established; it must not remain open until unrelated jobs make the whole target pass. |
| 2026-11-29 | Corrected the latency sample and added adaptive sharding plus workflow-file fanout investigation immediately after stress relocation. | Across 20 runs, initial queue wait had a 2s median and 14m31s max; first-runner-to-gate was 10m38.5s median including internal queueing; estimated processing critical path was 10m14.5s. The earlier 12m04s figure was workflow-created-to-gate, not execution. Run 46282854426 shows a workflow-file change triggering full fanout and needs investigation. |
| 2026-11-29 | Parked C1a–C1c until external Warrant proof work is available. | This chat has no Warrant PR; the Kiln team should not own functional-prover changes. Keep only the future integration interface on the Kiln roadmap. |
| 2026-11-30 | Refreshed merged and open delivery rows from the living delivery tracker. | L0 and N0/N1 are merged through PRs #20389 and #20397; S11 #20464, S12 #20466, and S14 #20471 remain open pending their exact-head hosted checks. Existing Warrant and paused-native boundaries are unchanged. |
| 2026-11-30 | Added S15 as a measurement-only Mac phase-attribution task. | Current main's long Mac acceptance and Flutter iOS phases need per-command measurements before another reuse, parallelism, or gate proposal; historical 21ffb921 timings are motivation, not a current-head baseline. |

## Tracking convention

Use `Planned`, `In progress`, `Blocked`, `Paused`, or `Done` in each status cell. Assign a
named owner before implementation, link the PR while open, and mark `Done` only
after the completion checks are evidenced. Record any new discovery or
priority/dependency change in the log with its date and evidence. Specs are
committed before their implementation PRs; each code PR runs the repository's
security review and CI monitoring workflow before merge.
