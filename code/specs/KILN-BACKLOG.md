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

Evidence below is from the repository at `9db4513a09d4b4870852e2ded7313dd2984c44dc`
(2026-11-30). Legacy-file counts were refreshed at `10376da05816dbab6a63c761239979a1f2abd156`
(2026-12-01); other inventory entries retain the baseline unless stated. The living
tracker in PR #20390 records the latest reviewed deliveries and hosted measurements.

| Area | Current state | Evidence |
|---|---|---|
| Legacy build descriptions | 6,188 tracked `BUILD` files and 4,497 tracked `BUILD_windows` files remain. | `git ls-files '*/BUILD' '*/BUILD_windows'`; these supersede the older 2026-11-11 counts in KILN00. |
| Main build path | Go `build-tool` still selects and executes package `BUILD` scripts; `ci.yml` builds and invokes it for repository builds. | `.github/workflows/ci.yml` build and platform jobs; `code/programs/go/build-tool/`. |
| Kiln executable | The CLI exposes `version`, `verify-vectors`, native `plan`, `legacy-plan`, `explain`, `record`, `record-merge`, and sandbox helper commands. There is no native `build` or `lint` command. | `code/programs/go/kiln/main.go` and its usage text. |
| Existing Kiln components | Key encoding, source/host interfaces, environment scrubbing, ledger, legacy planning, sandboxing, trace recording, and census code exist. | `code/programs/go/kiln/internal/{key,source,host,envscrub,ledger,legacy,sandbox,record,trace,traced}` and `code/kiln/legacy/`. |
| Native language | A bounded structural planner handles one native `kiln 1` package; the complete BUILD-language parser/expander and language conformance corpus remain unimplemented. | KILN01 remains a draft. `code/programs/go/kiln/nativeplan.go` and KILN05 cover the limited `plan` slice; KILN02 key vectors are separate. |
| Rules and tools | No native `code/kiln/rules/`, `code/kiln/TOOLS`, or `code/kiln/lint.toml` exists. | `code/kiln/` contains legacy policy files only. |
| CI integration | Required CI contains the legacy build-tool path. A dedicated `kiln-sandbox` job exercises recorder/sandbox behavior and repeats restart/signal cases; it does not plan or build repository targets natively. | `.github/workflows/ci.yml`, `kiln-sandbox` job. |
| Latency | Corrected sample: across 20 runs, initial queue wait had a 2s median and 14m31s maximum; first real runner start to CI gate had a 10m38.5s median, including internal queueing; estimated processing critical path was 10m14.5s. The earlier 12m04s figure was workflow-created-to-gate, not execution time. | Historical sample is in `/tmp/kiln-pr-latency-baseline.json`; treat these as proxies until required-check boundaries are measured directly. |

## Ordered work

Each item is intended to be a small, reviewable change. Dependencies are IDs in
this list. Status and PR fields are updated as work starts and merges; re-order
only with an entry in the discovery log below.

| ID | Priority / status | Work and completion checks | Depends on | Owner | PR |
|---|---|---|---|---|---|
| L0 | P0 · Done | Relocate repeated restart/dying-thread stress from required checks to scheduled/manual stress while retaining the required one-pass sandbox, parser, and capability validation. The PR recorded before/after execution and queue measurements, preserved the repeated stress trigger, and documented the time saved; completion is independent of the overall 10-minute target. | — | `/root/kiln_pr_latency` | [PR #20389](https://github.com/adhithyan15/coding-adventures/pull/20389) |
| S0 | P0 · In progress (delivered; adaptive-gain measurement pending) | Investigate adaptive inner-loop sharding for large affected-package sets, using the Go build-tool's existing weighted-shard support while preserving complete test coverage. Completion: affected packages and required tests are assigned exactly once (or with deliberate, documented duplication); shard selection is deterministic and reports all weights/results; a differential fixture covers small and large sets; end-to-end timing shows a real critical-path reduction without dropping coverage. | L0 | `/root/kiln_native_design` + CI owner | [PR #20413](https://github.com/adhithyan15/coding-adventures/pull/20413) |
| T0 | P0 · In progress | Drive the complete required inner-loop PR path below 10 minutes, with queue delay measured separately. Completion: representative required checks complete under 10 minutes repeatedly, with per-job before/after timing and no reduced required correctness coverage. Scheduled full-repository builds can remain longer, with their own improvement work. | L0, S0, and measured follow-up changes | Kiln + CI owners | — |
| T1 | P0 · Done | Investigate why a workflow-file change caused full fanout in CI run [46282854426](https://github.com/adhithyan15/coding-adventures/actions/runs/46282854426). Completion: record the changed paths, selector decision, and resulting package/test set; identify whether fanout is required by workflow semantics or a fixable invalidation edge; add a regression fixture and only narrow selection where the affected-work evidence is complete. | L0 | Kiln + CI owners | [PR #20453](https://github.com/adhithyan15/coding-adventures/pull/20453) |
| S11 | P0 · Done | Add an in-memory index of BUILD roots to reduce repeated repository discovery. Paired metadata exports measured 66.389s to 59.387s (10.5%); the three index-only artifacts were identical. | L0 | Kiln implementation owner | [PR #20464](https://github.com/adhithyan15/coding-adventures/pull/20464) |
| S12 | P1 · Done | Add a necessary-literal guard before the metadata-reference regular expressions. Derive the exact marker set from the existing basename/directory maps; skip matching only when a line contains none of those literals. Differential tests preserve references including `nil`; the S12-only A/B exports were byte-identical before the separate Windows bootstrap correction. Same-checkout measurements show about 3.86s mean reduction in the isolated metadata validator and about 13.72s (16.7%) combined reduction in graph/steps plus full-plan export. | — | `/root/kiln_runtime` | [PR #20466](https://github.com/adhithyan15/coding-adventures/pull/20466) |
| S14 | P0 · Done | Move unchanged ADJ/conformance consumers into a required parallel job, retain full-tree metadata and setup, and fix direct-input triggers. Hosted run 46354397119 passed metadata in 463s and the capability-positive consumer job in 337s. The jobs ran without overlap because of scheduling; the full required-path processing estimate was 6,166s with Mac build dominant. These observations are not a causal comparison or an under-600s result. | S11, S12 | Kiln + CI owners | [PR #20471](https://github.com/adhithyan15/coding-adventures/pull/20471) |
| S15 | P0 · Done (measurement only) | Add labeled Bash `time` records for the current-main Mac SwiftUI/Rust and Flutter iOS foreground build/test commands. Preserve argv, environment, cwd, stream payloads, exit behavior, gate order, app assertions, SDK eligibility, and queue accounting. Completion: a lightweight shell harness proves success/failure/pipefail/command-substitution behavior on local Bash and macOS Bash 3.2; successful hosted commands emit labeled timing records. Bash 3.2 may exit on a failure before printing its timer, so this change preserves errexit and does not promise a failure timing line. This PR makes no speed claim and authorizes no cache, output reuse, or gate change. | S14 | Kiln + CI owners | [PR #20476](https://github.com/adhithyan15/coding-adventures/pull/20476) |
| D0 | P3 · Paused | Defer certificate-aware dependency cutoffs until the separate Warrant proof work lands and is reviewed. Keep a future provider/consumer certificate interface as an integration point; do not implement certificate production, consume proofs for selection, or skip any package work in this Kiln queue yet. | External Warrant work | No Kiln implementation owner | — |
| C1a | P3 · Paused (external dependency) | External Warrant work: return a checked functional proof certificate for one exact query through its CNF/DRAT path; missing or invalid DRAT fails closed. This is query proof only, not source correspondence, purity, effects, runtime equivalence, or safe dependency cutoff. Revisit only after the upstream artifact lands. | External Warrant work | Warrant workstream; no Kiln ownership | — |
| C1b | P3 · Paused (future integration) | Future Kiln integration: bind a narrow provider certificate to source and typed behavioral contracts for pure bit helpers in `code/packages/typescript/game-input-frame/src/digital.ts`, using the existing TypeScript AST → trusted WIR pipeline and restricting to `u64` masks and slots 0–63. Require source re-derivation, totality, preconditions, and effect checks; changed source, contract, imports, assumptions, verifier, or profile invalidates evidence. | C1a | Unassigned after external artifact review | — |
| C1c | P3 · Paused (future integration) | Future Kiln integration: prove a consumer obligation from the provider contract using `bit_is_set(set_bit(m, i), i)`, for every provider satisfying that contract. Reordered `|` operands should preserve the proof; `|` → `&` must produce a SAT counterexample; wrong-provider or stale/forged/missing/effect/precondition/contract/tool evidence must fail closed. This can inform a proof-phase reuse interface only; it does not justify skipping build, link, runtime, reducer, or package tests. | C1a, C1b | Unassigned after external artifact review | — |
| N0 | P0 · Done | Specify the first native-language slice as a KILN05 fixture-only `kiln plan` contract. Keep KILN01 marked draft until its full grammar and diagnostics are deliberately accepted. Completion: a narrow spec amendment identifies the implemented subset, explicit rejections, CLI contract, test vectors, and platform behavior; no implementation precedes that spec commit. | — | `/root/kiln_native_plan` | [PR #20397](https://github.com/adhithyan15/coding-adventures/pull/20397) |
| N1 | P0 · Done | Finish the first deterministic native planner: `kiln plan --root DIR --package REL`, selecting one `kiln 1` package and emitting a stable structural plan. Use the in-repo `.tokens` / `.grammar` shared lexer/parser path; do not hand-write a parser. Initial contract: literal `inputs`, `test-inputs`, `tools`, `outputs`; `build` and `test` phases; argv steps and four built-ins; explicit errors for rules, fetch, interpolation, and unsupported constructs. Completion: golden input/plan/error vectors, stable output across runs/platforms, correct build-before-test edge, path containment, and no key/cache claim before recipe encoding is specified. This is a narrow step toward replacement; it does not outrank measured CI speed work. | N0 | `/root/kiln_native_plan` | [PR #20397](https://github.com/adhithyan15/coding-adventures/pull/20397) |
| N2 | P1 · In progress (accepted spec; implementation plan reviewed) | Execute one N1-planned package as an uncached, serial build followed by a mandatory nonempty test in separate disposable workspaces. Pin caller-supplied static Linux/amd64 tools by exact SHA-256, freeze inputs and the private runner, acquire a stable namespace-init handle before tool entry, and require positive reaping acknowledgement before output import or cleanup. Completion: the required sandbox fixture proves input separation, literal argv, regular output handoff, failures/cancellation, confined paths and no host/external network access. No source publication, scheduler, cache, ledger or selector expansion. This is a native execution milestone, with no current CI-speed claim. | N1 | `/root/kiln_n2_spec` with root/Astra review | [#20572](https://github.com/adhithyan15/coding-adventures/pull/20572) (spec merged; implementation unpublished) |
| N2x | P1 · Planned prerequisite | Specify and validate the compiler/SDK/tool closure and host-specific isolation needed for a real package migration on every supported platform, including Linux. N2 static fixture tools do not constitute a Go SDK closure. Keep this separate from the one-host execution fixture and reusable rules. | N2 | Kiln + platform owners | — |
| N3 | P1 · Planned | Migrate one small, real package as a cross-platform native vertical slice; current candidate is `code/packages/go/bitset` (one of 46 similar no-requires/equal-build candidates). Completion: its native description builds/tests on Linux, macOS, and Windows; old/new behavior is compared to a preserved git revision or checked-in test fixture (do not create a native `BUILD` beside a legacy `BUILD_windows`); the chosen package runs natively in CI without weakening required checks. | N2, N2x | Kiln implementation owner + package owner | — |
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
| 2026-11-30 | Marked N0/N1 complete after PR #20397 merged and selected S12 from the measured metadata-validator profile. | `metadataPatternReferences` spends about 5.3s in Go regexp matching on the repository scan; a necessary-literal guard is specified as semantics-preserving and will be retained only with differential parity and repeatable same-checkout savings. |
| 2026-11-30 | Measured the S12 literal screen on the fixed `7e313c2d` worktree based on `9db4513a`, using Go 1.26.1/Linux amd64 and `GOMAXPROCS=4`. | Precompiled validator test ran two times per variant in A-B-A-B order: original 6.854s/6.350s, candidate 2.581s/2.906s. Each graph-plus-steps and all-language plan phase ran two times per variant in A-B-B-A order: means 41.280s→35.339s and 40.965s→33.184s. At S12 source head 7e313c2, outputs were byte-identical (6,140 graph packages; 6,139 steps/plan packages; 14,734 edges; 3 shards). A separate per-file differential checked 20,343 tracked candidates, including nil outputs. The later cherry-pick from PR #20463 intentionally changed Windows package recipes/exports, so S12 parity does not compare the final combined branch to the original control. These are metadata/export phases, not hosted CI wall time. |
| 2026-11-30 | Refreshed merged and open delivery rows from the living delivery tracker. | L0 and N0/N1 are merged through PRs #20389 and #20397; S11 #20464 and S14 #20471 remain open; S12 #20466 has merged. Their exact-head hosted checks are recorded in the tracker. Existing Warrant and paused-native boundaries are unchanged. |
| 2026-11-30 | Added S15 as a measurement-only Mac phase-attribution task. | Current main's long Mac acceptance and Flutter iOS phases need per-command measurements before another reuse, parallelism, or gate proposal; historical 21ffb921 timings are motivation, not a current-head baseline. |
| 2026-12-01 | Verified and cleaned the last delivery PR, #20413, bringing the delivery batch to 22 merged PRs. Marked T1, S11, S14 and S15 delivered; retained S0's pending hosted adaptive-gain measurement and the overall T0 target. | Every reviewed PR head and full canonical integration tree was verified before normal worktree/branch cleanup. S15 produced all 53 unique Mac timing records; its completed required-path processing estimate was 2,762s, so it does not satisfy the 600s target. Runner waits are separate and no cross-head causal gain is claimed. |
| 2026-12-01 | Reprioritized the existing N2 spec-finalization item after the delivery batch landed; implementation remains on hold pending the amended spec review and commit. Carried the protected N2/N2x scope onto current main without reverting N0/N1 or S12 completion. | Astra's current-code review conditionally supports one private uncached serial fixture after stable init-handle, frozen-runner budget and frozen-inventory gaps are explicit. Measured Mac follow-ups lack a matched-host experiment; this advances native replacement without claiming a present CI reduction or expanding into scheduler/cache infrastructure. The original drafts remain backed up and retained in a named local stash. |

| 2026-12-01 | Published accepted N2 spec as draft PR #20572 at `91d735a26b918e104d5b3f0a72d25d4df4acb953`; root and Astra accepted the bounded implementation plan. Clarified that the native supervisor reuses sandbox-init isolation while the legacy traced `RunExec` spawn/wait stays unchanged. | Atomic init pidfd and private authorization gate precede tool entry; exact terminal wait and private acknowledgement precede import/cleanup. Implementation proceeds in reviewed stages after this clarification is committed, beginning with frozen input admission and unchanged N1 planner behavior. Required non-skipped sandbox acceptance remains outstanding; no current CI-speed claim. |

| 2026-12-01 | Verified the external specification-only merge of #20572 and accepted local Stage1–3A source checkpoints; proceed to the public build/check command and actual static CLI fixture. | The merged head `3e1b595dead4caeca7c438ba83a3babced759e82` contains only the specification/backlog; its full canonical integration tree matches `0351e405b4ace78a35006f44269beb58faae4a86`. Unpublished implementation remains protected in the existing N2 worktree. Root/Astra accepted Stage3A at `3d98cbf0b6c9dd95d3163a6f5d89271a48a03c8e`; eight selected tests pass locally, while five namespace cases skip because the existing fixture cannot mount `/etc`. Those skips are not runtime acceptance. A follow-up implementation PR needs complete code/docs, a fresh exact security review and required non-skipped actual-CLI acceptance before completion. No current CI-speed claim. |

## Tracking convention

Use `Planned`, `In progress`, `Blocked`, `Paused`, or `Done` in each status cell. Assign a
named owner before implementation, link the PR while open, and mark `Done` only
after the completion checks are evidenced. Record any new discovery or
priority/dependency change in the log with its date and evidence. Specs are
committed before their implementation PRs; each code PR runs the repository's
security review and CI monitoring workflow before merge.
