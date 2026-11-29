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
| Latency | Preliminary workflow proxy: latest successful PR workflow median 12m04s, with 15/20 runs over 10m; metadata-contract job median 7m37s (13m49s max); macOS build median 18m29s over 7 runs; 3 Kiln sandbox runs took 14–19m. These are not authoritative required-gate timings and may include scheduling gaps. | The supplied historical sample is in `/tmp/kiln-pr-latency-baseline.json`; establish authoritative required-check wall time and queue delay separately in T0. |

## Ordered work

Each item is intended to be a small, reviewable change. Dependencies are IDs in
this list. Status and PR fields are updated as work starts and merges; re-order
only with an entry in the discovery log below.

| ID | Priority / status | Work and completion checks | Depends on | Owner | PR |
|---|---|---|---|---|---|
| L0 | P0 · In progress | Measure the required PR-check path and split repeated restart/dying-thread stress from the required path into scheduled/manual stress. Preserve one-pass sandbox, parser, and capability coverage as required checks. Completion: before/after timing separates queue delay and job execution; the repetitions leave required CI and still run on their scheduled/manual trigger with failures reported; record the sandbox minutes saved. This focused PR can complete even if the whole required path is still over 10 minutes. | — | `/root/kiln_pr_latency` | [PR #20389](https://github.com/adhithyan15/coding-adventures/pull/20389) |
| T0 | P0 · Planned | Drive the complete required inner-loop PR path below 10 minutes, with queue delay measured separately. Completion: representative required checks complete under 10 minutes repeatedly, with per-job before/after timing and no reduced required correctness coverage. Scheduled full-repository runs can remain longer, with their own improvement work. | L0 and measured follow-up changes | Kiln + CI owners | — |
| D0 | P0 · In progress | Pilot certificate-aware dependency cutoffs using the existing Warrant/VER/certificate machinery. A provider proof must bind the exact artifact, a typed behavioral contract, and effect constraints; a consumer proof must show that it satisfies all obligations for every provider meeting that contract. An unchanged API/signature hash alone is insufficient. Completion: a report-only, real dependency pilot checks no-op, implementation-only same-signature behavior change, exported contract change, and declared effects; records observed artifacts and timing; the consumer retains its validation certificate only when the provider certificate satisfies its full declared obligations. No compile/link/runtime/test is skipped from signature equality alone, package API plus passing tests is not a proof, and missing/incomplete/unsupported proof falls back to ordinary dependency closure. No skip is enabled until independent review accepts the soundness argument. | L0 | `/root/kiln_native_design` + Kiln coordinator | — |
| C1a | P1 · In progress (spec first) | Make `warrant-ir::sym::Prover` return a checked functional proof certificate for the exact query, using the existing CNF/DRAT path. Missing or invalid DRAT must fail closed; test the returned certificate against that exact formula. This proves only the query result: it does not establish source correspondence, purity, effects, runtime equivalence, or safe dependency cutoff. | D0 | `/root/warrant_functional_cert` | — |
| C1b | P1 · Planned | Bind a narrow provider certificate to the current source and typed behavioral contract for the pure bit helpers in `code/packages/typescript/game-input-frame/src/digital.ts`, reusing the existing TypeScript AST → trusted WIR pipeline. Restrict the domain to `u64` masks and slots 0–63; declare and check totality, preconditions, and the no-effect subset. Completion: every edit re-derives the authoritative formula from source, the fresh DRAT proof checks, and changes to source, contract, semantic imports, assumptions, verifier, or profile invalidate it. | C1a | Warrant + TypeScript package owners | — |
| C1c | P1 · Planned | Prove one consumer obligation from provider contracts, using the restricted term `bit_is_set(set_bit(m, i), i)`. The proof must quantify over every provider implementation that satisfies the typed contract, not read a preferred provider body. Completion: reordering the `|` operands in a same-contract provider preserves the consumer proof; changing `|` to `&` yields a SAT counterexample; missing, forged, stale, wrong-provider, undeclared-effect, false-precondition, contract, or tool changes invalidate the result. Keep this report-only and scoped to the proof phase; measure it independently and make no whole-package test/build skip claim. | C1a, C1b | `/root/kiln_native_design` + `/root/warrant_functional_cert` | — |
| N0 | P0 · In progress | Specify the first native-language slice as a KILN05 fixture-only `kiln plan` contract. Keep KILN01 marked draft until its full grammar and diagnostics are deliberately accepted. Completion: a narrow spec amendment identifies the implemented subset, explicit rejections, CLI contract, test vectors, and platform behavior; no implementation precedes that spec commit. | — | `/root/kiln_native_plan` | — |
| N1 | P0 · In progress (spec first; implementation waits for N0) | Implement the first deterministic native planner: `kiln plan --root DIR --package REL`, selecting one `kiln 1` package and emitting a stable structural plan. Use the in-repo `.tokens` / `.grammar` shared lexer/parser path; do not hand-write a parser. Initial contract: literal `inputs`, `test-inputs`, `tools`, `outputs`; `build` and `test` phases; argv steps and the four specified built-ins; explicit errors for rules, fetch, interpolation, and other unsupported constructs. Completion: golden input/plan/error vectors, stable output across runs/platforms, correct build-before-test edge, path containment, and no key/cache claim until recipe encoding is specified. | N0 | `/root/kiln_native_plan` | — |
| N2 | P0 · Planned | Execute one planned action in a private, disposable work root with declared inputs/tools/outputs and scrubbed environment. Completion: a no-network build/test fixture proves isolation, output collection, failure reporting, cleanup, and platform-specific enforcement; plan and execution consume the same structural action. | N1 | Kiln implementation owner (assign at kickoff) | — |
| N3 | P0 · Planned | Migrate one small, real package as a cross-platform native vertical slice; current candidate is `code/packages/go/bitset` (one of 46 similar no-requires/equal-build candidates). Completion: its native description builds/tests on Linux, macOS, and Windows; old/new behavior is compared to a preserved git revision or checked-in test fixture (do not create a native `BUILD` beside a legacy `BUILD_windows`); the chosen package runs natively in CI without weakening required checks. | N2 | Kiln implementation owner + package owner | — |
| R0 | P1 · Planned | Add the minimum reusable rule and pinned-tool description needed by the vertical slice. Define native rule loading and tool identity before migrating more packages. Completion: a second package reuses the rule without duplicating recipes; undeclared tools fail closed; no machine-specific paths or unpinned tool identities enter the plan. | N1, N3 | Kiln implementation owner | — |
| C0 | P1 · Planned | Add hybrid CI discovery: native marked packages go to Kiln, remaining packages stay on the current selector. Completion: a corpus covering native, legacy, changed dependency, and malformed marker cases has deterministic selection; no package is silently omitted or run twice; required checks remain under 10 minutes. | N1, N3 | Kiln + CI owners | — |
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
- A dependency cutoff based on interface similarity is an experiment, not a
  promised optimization. Until a behavioral contract and its witnesses prove
  an edge safe to skip, retain the conservative dependency closure.
- The current certificate pilot has a deliberately narrow evidence ladder:
  checked DRAT for one exact formula; then source/contract/effect binding for
  restricted pure TypeScript bit operations; then a consumer proof valid for
  every provider satisfying that contract. Existing proofs that omit source
  correspondence, effect bounds, or executable behavior are not sufficient to
  skip package validation. Dropped return paths, vacuous guards, or different
  symbolic semantics must be rejected or remain unresolved and fail closed.
- Uncertainty is classified explicitly: the existing AST-to-WIR pipeline and
  finite bit-operation proof can establish selected Boolean properties. The
  pilot does not yet establish general TypeScript purity, effect completeness,
  whole-package equivalence, or build/link/runtime/reducer/test validity.
- The initial native slice's public contract is the architect-reviewed
  `kiln plan --root DIR --package REL` interface recorded in N1. Its precise
  package boundaries and accepted grammar remain open until N0's spec review.

## Reprioritization and discovery log

| Date | Change | Evidence / reason |
|---|---|---|
| 2026-11-29 | Started this backlog; placed required-check latency first, followed by the narrow native parser/planner slice. | User set a required PR-check target below 10 minutes and native replacement as the priority; architecture advisor supplied the initial `kiln plan` contract. |
| 2026-11-29 | Kept shadow reuse as a measured, bounded option after native planning/execution begins. | Existing Go-only selector/recording stack is present, but it is not native build support; compare measured required-path savings before expanding it. |
| 2026-11-29 | Added a high-priority contract-cutoff investigation before enabling any caller skip. | User reversed KILN00's prior non-goal; unchanged API/signature hashes do not by themselves prove that consumers' tested behavior is unchanged. |
| 2026-11-29 | Split the latency work into the bounded stress-relocation PR and the overall under-10-minute required-check target. | The first PR may be complete once preserved coverage and measured savings are established; it must not remain open until unrelated jobs make the whole target pass. |
| 2026-11-29 | Recorded the preliminary latency sample with a caveat and strengthened the cutoff pilot to require compositional provider and consumer evidence. | Historical successful workflow runs suggest over-10-minute inner loops, but the sample is not an authoritative required-gate baseline and conflates scheduling gaps. Provider certificates must bind exact artifacts, typed contracts, and effects; consumer certificates must satisfy all provider obligations. |
| 2026-11-29 | Linked the active latency PR and split the certificate experiment into three bounded proof stages. | PR #20389 relocates repeated sandbox stress. Warrant's functional prover must first return a checked exact-query certificate; source/contract/effect binding and compositional consumer reuse are separate later claims. A proof-phase result alone does not validate a package build or runtime. |

## Tracking convention

Use `Planned`, `In progress`, `Blocked`, or `Done` in each status cell. Assign a
named owner before implementation, link the PR while open, and mark `Done` only
after the completion checks are evidenced. Record any new discovery or
priority/dependency change in the log with its date and evidence. Specs are
committed before their implementation PRs; each code PR runs the repository's
security review and CI monitoring workflow before merge.
