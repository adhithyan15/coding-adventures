# Exploratory local reader, knowledge assets and CPU replay

This experiment implements a trainable byte-grounded reader, typed compilation,
LLM-authored candidate rulebooks, installed reader/rulebook CAS packages, CPU
execution, immutable corrections and model-free replay. It **does not establish
medical accuracy**. All source-bank prose is generated locally by the pinned
MIT-licensed Phi-4-mini teacher; there are no real patient notes here. Structural
fixtures and intended synthetic labels are not clinician adjudication.

The architecture is extensible through schemas and assets. This pilot covers
eight concepts, two experiencers and two times, within a 192-byte reader context.
Its rulebook interface is positive Datalog over atoms. Numerical dose arithmetic,
general diagnosis, arbitrary specialties, authenticated clinical publication,
automatic cross-case invalidation and a trained second planner are not shown.

## Reader results

Strict matching requires the exact original byte span **and all seven semantic
attributes**. F1 is computed over frames, not token overlap. The reported test
notes are compositions of held-out semantic source families, not independent
patients. These are sequential exploratory runs: v2/v3 reuse the same synthetic
test set, so they are not a confirmatory benchmark or an unbiased model-selection
comparison. Thresholds are selected on dev within each run.

| Run | Parameters | Initialization / additional updates | Training source families | Test notes | Strict F1 | Completely correct notes | Byte-valid notes |
|---|---:|---|---:|---:|---:|---:|---:|
| [v1](pointer-student-v1/manifest.json) | 113,436 | Random / 1,000 steps | 17 | 32 | 0.0000 | 0/32 | 32/32 |
| [v2](pointer-student-v2/manifest.json) | 655,260 | Existing ADJ106 encoder, new heads / 1,500 steps | 40 | 64 | 0.0342 | 0/64 | 64/64 |
| [v3](pointer-student-v3/manifest.json) | 655,260 | Local update of v2, fresh AdamW / 1,500 steps | 40 | 64 | 0.0870 | 0/64 | 64/64 |

v1 has 69 gold / 79 predicted / 0 correct frames. v2 has 135 / 99 / 4;
v3 has 135 / 141 / 12. v3 identifies 102 exact spans but only twelve complete
semantic frames correctly. Its final batch loss is 0.00516 and dev F1 is 0.594,
while test F1 remains 0.087: low training loss and exact citations do not confer
generalization. The labels themselves are automatically screened silver and may
contain semantic errors. No frontier comparator was run.

Actual gradient-loop wall times, including compilation, are 211.6, 409.1 and
407.0 seconds. v2/v3 process peak RSS is 538,546,176 / 544,735,232 bytes, measured
on Linux with JAX CPU, Python 3.12.14, NumPy 2.2.6, JAX 0.4.38 and Optax 0.2.4.
Their 64-note NumPy test passes take 3.53 / 3.33 seconds. These exploratory
process measurements are not Mac benchmarks, latency distributions or minimum
deployment requirements. The 3.8B local teacher is separate from these students.

Each student directory contains its original numeric weights, manifest and full
unedited test predictions. v3's intermediate weight-only checkpoint manifests
are retained in [pointer-student-v3-checkpoints](pointer-student-v3-checkpoints);
the three intermediate weight files remain local. New optimizer state is
explicitly recorded; no bitwise training replay across hardware is claimed.

## Synthetic data and scale

[pointer-bank-v1](pointer-bank-v1) records an interrupted eight-thread attempt
with no returned clauses. [pointer-bank-v2](pointer-bank-v2) records fourteen
returned clauses from an interrupted four-thread attempt; an overly narrow
historical-language screen caused false rejections. Neither is silently counted
as successful data collection.

[pointer-bank-v3](pointer-bank-v3) contains 64 returned clauses: 39 accepted
silver and 25 rejected. The first student used an immutable first-39-record
snapshot, [pointer-training-bank-v1](pointer-training-bank-v1), with 23 accepted
clauses in 17 train / 3 dev / 3 test families. Its historical screen/code epoch
is retained in Git; later source screens must not be substituted for that run.

[pointer-bank-v4](pointer-bank-v4) preserves the complete parent ledger and
repair attempts. Thirty-nine additional teacher calls, at most two per rejected
clause, produce 52 accepted / 12 rejected clauses: 40 train / 6 dev / 6 test
families. Acceptance is a conservative lexical screen, not an independent
clinical annotation. No repair upgrades a label to gold. Every accepted or
rejected attempt and the source-code snapshot remain available for inspection.

The scale run actually writes **100,000 distinct normalized training
compositions**, 128 dev and 128 test compositions in 198 JSONL shards, totaling
112,239,353 JSONL bytes. It still has only forty training source families.
The [100k manifest](pointer-shards-100k-v1/manifest.json), settings and summary
are committed; the 112 MB shard bodies and disposable SQLite index remain at
`/workspace/medical-extractor-design/pointer-shards-100k-v1` in this workspace.
The manifest SHA-256 is
`501b0585fe2216ae3b50f8c83c56ef869731f6e7ebdce83f9a10cd5bd77a84ba`.
A complete, reviewable [smoke export](pointer-shards-smoke-v1) contains 256 train
/ 16 dev / 16 test compositions. Sharding streams one shard at a time with
disk-backed deduplication; source families are assigned before composition.

The training experiments sample virtual compositions online rather than reading
the 100k export. v1 sees 8,000 batch records, and each v2/v3 stage sees 12,000.
Virtual-pool size is not the count of distinct training texts observed.

## Local rulebook authoring and a real scope defect

The local teacher drafts rules from an unchanged inherited FDA-label quotation,
declared input signatures, a reader vocabulary and a finite output domain.
Independent structural controls are supplied outside the authoring prompt.
The quotation is inherited from ADJ's MYCIN dose-cap asset; its current clinical
currency and applicability have not been established in this experiment.
The categorical `dose_review(ceftriaxone)` output is not a numeric dose decision.

| Attempt | Observed result |
|---|---|
| [Draft v1](rulebook-draft-v1) | Rejected: undeclared relation / signature mismatch; raw response retained |
| [Draft v2](rulebook-draft-v2) | Native grammar initialization failed with exit 139; no completion returned; driver failure retained |
| [Draft v3](rulebook-draft-v3) | Rejected: invented warrant text absent from source bytes; raw response retained |
| [Draft v4](rulebook-draft-v4) | Typed, byte-grounded candidate passed the original eight controls |

Draft v4 returns two identical rules; both are preserved verbatim, and do not
constitute independent supporting evidence. Its shared `$Subject` variable
allows both conditions about the **mother** to trigger the patient's flag.
Changing just one condition's experiencer prevented the join, so the earlier
eight tests missed this defect. The expanded thirteen-case suite includes joint
qualifier changes and records the failing `both_other_experiencer` result.

The correction preserves the model-authored rules and adds a typed input
contract: patient, affirmed, certain and current. The compiler lowers that
contract into a CPU-filtered view; its JSON snapshot is a separately cited CAS
source. This corrected candidate passes all thirteen controls with **zero new
model calls or training steps**. The original raw proposal, eight-test result,
expanded failing result, correction and both executions remain immutable.
The compiler also reserves generated view names and package delimiters so a
declared output cannot replace a filtered input or another package's relation.

This demonstrates inspectable error localization and a rulebook software update.
It does not establish that all clinically relevant errors are covered. A literal
proof can be fully verified while the interpretation or rule is medically wrong.

## End-to-end correction and offline replay

[platform-showcase-v4/summary.json](platform-showcase-v4/summary.json) records:

- A failing scope-control case and revision using a new rulebook with the same
  saved case interpretation.
- A saved reader inference on the **first** held-out composition, not a selected
  success: zero of three gold frames correct, four predicted frames. Its
  correction uses the synthetic specification, not clinician adjudication.
- A same-logic rulebook-version update control with identical result bytes.
- Five exact decision replays, comparing `verification.json`, `result.json`
  and `explanation.txt` with zero model calls.
- A fresh socket-denied replay from a CAS physically containing no reader
  package or weights, with `neural_runtime_loaded: false`.

Every case keeps original bytes, interpretation, compiled program, source/code/
binary pins, proof, review requirements and revision-parent links. All assets
remain candidates and every case requires rulebook review. No clinical approval
is inferred from structural tests or proof verification. The observed scope
defect's original, fully verified trace is part of the evidence.

The native supervisor's memory/CPU enforcement probe and output/wall bounds were
tested on Linux. No Mac enforcement or OS filesystem-confinement claim is made.

## Reproduction and integrity

**Since 2026-12-25** the bundles in the current tree are not the recorded ones:
the ADJ trust codemod rewrote their programs, so the recorded software rejects
them. Replay the bundles as committed at
`12e4d47fa08c6a3c127c04b5148aedda106c444f` (`git archive` that commit's
`code/specs/data/medical-shorthand/evidence` into a private directory).

Run from `code/specs/data/medical-shorthand` with the isolated dependencies in
[requirements-train.txt](../../pointer/requirements-train.txt). Set `EVIDENCE`
to this evidence directory and `ADJ_CLI` / `ADJ_VERIFY` to the pinned native
executables. Existing bundles deliberately reject a different binary or compiler
identity; rebuilding a binary does not promise identical executable bytes.

```sh
EVIDENCE="$PWD/evidence/pointer-2026"
python -m pointer.cli replay "$EVIDENCE/platform-showcase-v4/replay-only-cas" "$EVIDENCE/platform-showcase-v4/corrected-case" --cli "$ADJ_CLI" --verify "$ADJ_VERIFY"
python -m pointer.shards "$EVIDENCE/pointer-bank-v4" /private/new-100k --count 100000 --eval-count 128 --per-shard 512 --maximum-bytes 192 --seed 117 --allow-silver
JAX_PLATFORMS=cpu OPENBLAS_NUM_THREADS=1 python -m pointer.experiment "$EVIDENCE/pointer-bank-v4" /private/new-student --adj106-encoder ../adj106-pv-causality/extractor/weights/silver/extractor_v2silver_step4500.npz --context 192 --batch-size 8 --steps 1500 --train-examples 1000000 --eval-examples 64 --encoder-update-scale 0.1 --allow-silver
JAX_PLATFORMS=cpu OPENBLAS_NUM_THREADS=1 python -m pointer.experiment "$EVIDENCE/pointer-bank-v4" /private/new-update --initial-student /private/new-student --batch-size 8 --steps 1500 --train-examples 1000000 --eval-examples 64 --encoder-update-scale 1 --checkpoint-dir /private/update-checkpoints --checkpoint-every 500 --allow-silver
```

Those commands start new runs, with new measured identities. They do not replace
historical records. Reader v1's source epoch is `451fcecb59`; v2's is
`15219844e1`; v3's is `f03bd0901b`. The original accepted rulebook was authored
under `4405fdf4de`; the repaired source bank under `d9968fee84`. Historical
byte-level file identities are in each manifest, with repair source snapshots
also stored alongside the ledger. Current compilation is pinned per case.

[ARTIFACTS.json](ARTIFACTS.json) lists original artifact byte lengths and hashes.
It excludes this explanatory document and later validation reports. The evidence
is a research foundation and negative-results record. Independently adjudicated
real clinical text, expert rule review and a frozen strong-model comparison are
needed before any paper claims near-frontier medical performance.
