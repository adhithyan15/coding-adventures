# ADJ-VER implementation queue

**Authority:** current queue, status, receipts, and discoveries for
the ADJ VER-uplift work described by
[ADJ-VER-adoption-roadmap](../ADJ-VER-adoption-roadmap.md). The main
[VER-BACKLOG](../VER-BACKLOG.md) keeps the compact program index;
this shard owns operational detail. Seeded 2026-12-17 at
origin/main `aad44db0448` (slice-3 merge day).

## Stage state

| Stage | State |
|---|---|
| S0 tracking | Roadmap on main; this shard seeds the per-package rows. |
| S1 manifests | DONE — all 17/17 `required_capabilities.json` present on main (the 4 gaps closed by other PRs; landing receipts untracked). |
| S2 warrants | IN PROGRESS — 2/17 on main (IR slice 1, adj-lang slice 2) plus off-table logic-core slice 1; 3 in flight (see queue). |
| S3 property plus fuzz | NOT STARTED. |
| S4 proof tier | NOT STARTED. |

## Current queue

| Order | Work | State / dependency |
|---|---|---|
| ADJ-S2-00 | adjudication-ir slice 1: endpoint table evidence | Merged as PR #21428 at `30a4c31f992`. |
| ADJ-S2-01 | adj-lang slice 2: resolve evidence (V3) | Merged as PR #21646 at `ca8ef896caf`. |
| ADJ-S2-02 | logic-core slice 1: unification evidence (`.warrant` + bindings + generated harness + BUILD shell gate + cascade) | Merged as PR #21770 at `e2cc7e6db8e3d490e1ddcab61c7ade765c17dab0` (head `451dccb39285e4e72c3c2440d52232bb00e7e93a`). 6 ops, 111/111 harness, both negctl caught. Required 2 conflict repairs (main drift); sec PASS inherits via byte-identical integrity checks. |
| ADJ-S2-03 | logic-engine slice 1: SLD enumeration evidence | Warehoused on `adj/ver-s4-logic-engine-enumerate` @ `bc01c9143a1` (5 commits: shims, doc fix, warrant, cascade+row, roadmap order fix). 5 ops / 31 cases, 91/91 harness, sec PASS round 1. Needs push-time rebase + fresh cascade + gates. (The engine-before-adj-lang order note is moot: adj-lang already landed.) |
| ADJ-S2-04 | rulebook slice 1: elicitation evidence rows R1–R9 (markdown bound to 9 executable twins, NOT `.warrant` DSL) | Warehoused on `adj/ver-s5-rulebook-elicit` @ `184fe12fbf6` (2 commits). String-heavy gateway claims do not project to op-table bytes without loss (recorded gap G1); DSL-ification is a follow-up. Sec review owed at promotion. |
| ADJ-S2-05 | audit-trail slice 1: schema round-trip (spec `/tmp/adj-slice6-spec.md`, build next) | SPEC DONE. Deepest unwarranted leaf (zero path deps). Carries the S2 order fix: surfaces BEFORE pipeline (pipeline depends on 8 unwarranted surface crates). |
| ADJ-S2-06+ | Remaining S2 packages in dependency order: polarity-modality → coverage → connector → round-trip → adversarial → clarification → pipeline → constraint-solver → CLI → demos | Queued. Each PR re-verifies order against Cargo.toml and reorders on mismatch (roadmap rule). |

## Per-package rows (S2)

| Package | Warrant on main | In flight / notes |
|---|---|---|
| logic-core | YES (slice 1, #21770) | Gap ledger in `code/specs/logic-core.warrant` (Display, to_f64, fresh ids, deep terms, LP00 get/reify). |
| logic-engine | no | Slice 1 warehoused (ADJ-S2-03). |
| adjudication-rulebook | no | Slice 1 rows warehoused (ADJ-S2-04, markdown form). |
| adjudication-ir | YES (slice 1, #21428) | Endpoint table evidence. |
| adj-lang | YES (slice 2, #21646) | Resolve evidence (V3). |
| adjudication-audit-trail | no | Slice 1 spec done (ADJ-S2-05). |
| adjudication-polarity-modality | no | — |
| adjudication-coverage | no | — |
| adjudication-connector | no | — |
| adjudication-round-trip | no | — |
| adjudication-adversarial | no | — |
| adjudication-clarification | no | — |
| adjudication-pipeline | no | After all 8 surface deps per order fix. |
| adj-constraint-solver | no | — |
| adj-lang-cli | no | After adj-lang; audit its 6 existing fuzz/property files in S3 prep. |
| adjudication-clinical-demo | no | Demos last. |
| adjudication-contract-demo | no | Demos last. |
| adjudication-tsa-demo | no | Demos last. |

Count: 3/18 package rows carry S2 evidence on main (17 roadmap
packages + logic-core, which the roadmap table omits): IR slice 1,
adj-lang slice 2, logic-core slice 1.

## Discoveries

* D1 (2026-12-17): the S2 tier sentence has TWO order inversions
  against Cargo.toml (adj-lang before logic-engine; pipeline before
  surfaces). The first is moot (adj-lang already landed); the second
  is fix-owed in slice 6 per the roadmap's re-verify rule. Trust
  `Cargo.toml`, not the sentence.
* D4 (2026-12-17): the seed version of this shard claimed 1/18,
  audited from a STALE checkout plus tail memory — the loop's own
  IR (#21428) and adj-lang (#21646) merges were forgotten. Shard
  counts must be re-derived from fresh origin/main + full git log,
  never from memory tails. Corrected same-day.
* D2 (2026-12-17): VER04 op-table DSL does not fit scripted-gateway
  evidence without lossy projection (slice-5 G1). Markdown rows
  bound to executable twins are the honest interim form.
* D3 (2026-12-17): warrant PRs convert the crate BUILD
  starlark→shell, REMOVING the crate from the boundary graph
  (adj-lang precedent); cascade = removal + repins. Rebase conflicts
  on cascade files resolve with main's side + fresh `sync-boundary`
  + fixup commit; author files must stay byte-identical (sec PASS
  inherits).
