# ADJ-VER: adoption roadmap for the VER bar on ADJ-family packages

The ADJ stack predates the VER program, so it was built without warrants,
property and fuzz evidence, or complete capability manifests. This spec
stages the uplift to the VER00 bar (unit tested, property tested, fuzzed,
formally verified, capability manifest audited), dependencies first, one
bounded change per PR. Mirrors the BVM11 adoption-roadmap shape.

## Baseline (audited 2026-12-12, origin/main 270a073790b)

Method: one warrant file, one capability manifest, and any fuzz/property
test presence checked per package directory. Counts, not quality judgments.

| package | warrant | caps manifest | fuzz/property tests |
|---|---|---|---|
| adj-lang | 0 | yes | 0 |
| adj-constraint-solver | 0 | NO | 0 |
| logic-engine | 0 | yes | 0 |
| adjudication-ir | 0 | yes | 0 |
| adjudication-rulebook | 0 | NO | 0 |
| adjudication-pipeline | 0 | yes | 0 |
| adjudication-coverage | 0 | yes | 0 |
| adjudication-connector | 0 | yes | 0 |
| adjudication-audit-trail | 0 | yes | 0 |
| adjudication-clarification | 0 | NO | 0 |
| adjudication-polarity-modality | 0 | yes | 0 |
| adjudication-round-trip | 0 | yes | 0 |
| adjudication-adversarial | 0 | yes | 0 |
| adjudication-clinical-demo | 0 | yes | 0 |
| adjudication-contract-demo | 0 | yes | 0 |
| adjudication-tsa-demo | 0 | yes | 0 |
| adj-lang-cli | 0 | NO | 6 files (content unverified) |

Totals: warrants 0/17, manifests 13/17, fuzz/property presence 1/17.
Example coverage is strong (adj-lang-cli alone runs ~1900 tests); the gap
is the VER ladder above examples, and the VER backlog never mentions ADJ.

## Stages

- S0 tracking (this spec): land the roadmap, add an ADJ shard under
  VER-BACKLOG.d/, seed per-package rows. Done when this PR merges.
- S1 manifests: add the 4 missing required_capabilities.json files
  (adj-constraint-solver, adj-lang-cli, adjudication-clarification,
  adjudication-rulebook) in one mechanical PR. Done when 17/17 parse
  against the schema and state only what the code does.
- S2 warrants bottom-up: one `.warrant` per package stating its claims
  in the VER00 §4 form, dependencies first (logic-core, then
  logic-engine, then adj-lang, then rulebook/ir, then surfaces,
  then pipeline, then CLI and demos; logic-core, logic-engine,
  adj-lang, and ir have landed, and rulebook landed as markdown rows
  (#21965 — its string-heavy claims do not project losslessly into
  VER00 §4 form). One package per PR. Each PR re-verifies order
  against Cargo.toml dependencies and reorders on mismatch (slice 4
  proved engine-before-lang; slice 6 proved surfaces-before-pipeline
  — the pipeline depends on 7 still-unwarranted adjudication-surface
  crates, ir already landed). Done when 18/18 packages carry a
  warrant the tooling accepts (18 counting logic-core).
- S3 property plus fuzz: per package, property tests over the repo pbt
  lanes and hostile-input fuzz harnesses over parser surfaces and
  engine entry points (no crates.io proptest/quickcheck, per
  supply-chain stance). Verify what adj-lang-cli's 6 existing files
  cover before writing new ones. One package per PR, same order as S2.
- S4 proof tier: SAT-backed proofs of claims-given-assumptions for the
  highest-risk claims first (SLD soundness in logic-engine, LR
  aggregation in the differential, grammar acceptance in adj-lang),
  using the on-main CDCL solver with DRAT certificates. Scoped per
  claim in each execution PR.
- S5 demos: the four demo harnesses meet the same bar last (they are
  harnesses, not the trust root, but they ship examples users copy).

## Rules

One bounded change per PR; spec (this document plus per-package warrant
text) before tests and code; meaningful local validation and a security
sub-agent review before every push; squash auto-merge per owner policy.
After every merge, log discoveries in the shard and reprioritize
safety/correctness first. Never weaken an existing test to fit new
evidence; a red existing test is a contract to satisfy.

## Open questions

- What the 6 adj-lang-cli fuzz/property files cover (audit in S3 prep).
- Which logic-engine claims enter S4 first (propose: SLD soundness).
- Whether demos need the full proof tier or stop at S3 (decide at S5).

## Amendments

- 2026-12-16 (slice 3): logic-core enters S2 first. The baseline audit
  omitted it, but it has zero workspace dependencies and is imported by
  nearly every ADJ crate (ir, engine, all checkers, rulebook, demos) —
  the trust root. S2 done = 18/18 counting logic-core. The VER-BACKLOG.d
  ADJ shard (S0) is still missing; seed it when slice 3 merges.
- 2026-12-17 (slice 4): S2 order corrected to logic-core,
  logic-engine, adj-lang. The text listed adj-lang before
  logic-engine, but adj-lang depends on logic-engine (Cargo.toml);
  the engine is the deeper trust root and ships first.
