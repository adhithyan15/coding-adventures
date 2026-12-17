# ADJ106 extractor v2 (two label layers): findings

> Phase 2c (silver spans from real narrative, README section 12) was tried and was **negative**: see the last
> section. v2 below remains the extractor of record.

Spec: README section 10 (written and committed before the code). Every number below is generated from
`results/*.json` (full tables: `results/tables.md`). Held-out **test** splits; the checkpoint (step 4000 of 4500)
and both thresholds (`item` 0.9, `other` 0.5) were selected on **validation** only. Trained on `phee` + the **final
mined** `template` tier + `real_naranjo`, train splits only. The benchmark directory was not read. v1's findings are
archived, unchanged, in `results/v1/FINDINGS_v1.md`.

Dataset sha256, computed by the training process from the bytes it read and checked against `data/manifest.json`
(`results/train_meta.json`, `training_data_files_sha256`):

| file | sha256 |
|---|---|
| template.jsonl.gz | `85ac989c2c2a9b2244075f1da077a81e9414aa6706b50a60caa98631bf02968e` |
| phee_train.jsonl.gz | `dd9f24c71220881548762c52bc5246b52e0fbf8de2ea7d3dd34335b7353cd235` |
| real_naranjo.jsonl.gz | `f115b160b0e86254c6d5c5f83f64b0f3033af835f1efe468de03a484882bcb51` |
| phee_validation.jsonl.gz (selection) | `faa7b962bb3830369588b15feadb218b5f537536c922e78c7836f96f88dec42f` |
| phee_test.jsonl.gz (test) | `31f6dae47d7e38b2947e5e2f3f471bc4271a50c1a86c4b5f43542ba9807eb1d2` |

The manifest the run read had sha256 `ff775f1189cfc04b278343e180cd29d3c0ee66a6ae532d448d22785184a14827`; after
training it gained one line (`aux_sha256["phee_stats.json"]`, the dataset-verifier follow-up), and its `files_sha256`
pins are unchanged. Code: `adj106_core.py` sha256
`5d39b9ba4b5d97f103b6d70d64b03b9f33d63dda49c9802abb5955406e5358ad`, hashed before step 1 and again after the last
step (`code_sha256` = `code_sha256_at_end`). Selected weights:
`weights/extractor_v2_step4000.npz`, weights sha256
`eae897910d978f585797a7f0530faac5e0ca96b46f36f8130fecb8ecac1cd612`.

## Model and cost

* 677,836 parameters: v1's encoder (D=128, 3 layers, 4 heads, FFN 512, byte vocabulary, 320-byte windows) with two
  heads, layer A (items, 45 labels) and layer B (everything else, 31 labels).
* Training: 4,500 steps, batch 32 windows (13 template / 11 PHEE / 8 real), seed 0, **99 min** wall on one pinned core
  (`taskset -c 0`, `nice 10`) while a local LLM inference job used cores 1-3.
* Inference, cold cache, one core, model + decode + gate + rulebook: PHEE 15 ms/doc (133 B), template 69 ms/doc
  (865 B), real 964 ms/doc (14.6 KB, 67 ms/KB). Peak RSS of the evaluation process 370 MB. (v1: 10 / 39 / 621 ms;
  the second head and the second Viterbi pass cost about 1.5x, and the box was busier.)
* Gold resolved per layer: 0 template train facts dropped (v1: 7,351), 880 PHEE train facts still dropped
  (within-layer overlaps, e.g. a drug labelled both suspect and concomitant); 186 template facts lost to window cuts.

## v1 versus v2 (test, same documents, same layered gold)

v1 = the committed v1 weights (one label layer, trained on the earlier template tier `d910a224`), re-run by v1's own
code from git (`v1_baseline.py`) with v1's validation-selected thresholds, on the **final** tier's test documents.
Both arms' records are scored by the same `evaluate.score_tier`. v1's originally reported numbers on the earlier
tier (`results/v1/`) were: template 48 / 3 / 49, 60 `no_subject`, item F1 0.879.

| tier | metric | v1 | v2 |
|---|---|---|---|
| template (157) | item span F1, overlap (bar 0.9) | 0.875 | **0.899** (not met) |
| template | item span recall / precision | 0.793 / 0.977 | 0.838 / 0.969 |
| template | all-class micro F1 overlap / exact | 0.448 / 0.323 | 0.679 / 0.505 |
| template | `drug_mention=suspect` F1 overlap | 0.160 | 0.657 |
| template | `ae_mention` F1 overlap | 0.266 | 0.507 |
| template | `drug_ae_link=present` F1 overlap | 0.256 | 0.494 |
| template | Naranjo item accuracy | 0.934 | 0.948 |
| template | category right / wrong / abstain (100 gold-answerable) | 44 / 4 / 52 | **79 / 5 / 16** |
| template | coverage of answerable / selective accuracy (bar 0.85) | 0.480 / 0.917 | 0.840 / 0.940 (met) |
| template | gold-abstain (57): correct abstain / false answer | 57 / 0 | 56 / 1 |
| template | abstain `no_subject` (all 157 docs) | **60** | **11** |
| template | abstain `key_fact_not_reported` / `contradiction` | 48 / 1 | 60 / 1 |
| real (18; 17 answerable) | item span F1 overlap | 0.794 | 0.815 |
| real | category right / wrong / abstain | 11 / 1 / 5 | 11 / 0 / 6 |
| real | coverage / selective accuracy | 0.706 / 0.917 | 0.647 / 1.000 |
| real, tables deleted | category right / wrong / abstain | 0 / 0 / 17 | 0 / 0 / 17 |
| PHEE (968) | `ae_mention` F1 overlap (bar 0.6) | 0.338 | **0.550** (not met) |
| PHEE | `drug_mention` F1 overlap, value-agnostic (bar 0.6) | 0.292 | **0.622** (met) |
| PHEE | `drug_mention=suspect` F1 overlap | 0.295 | 0.621 |
| PHEE | non-item micro F1 overlap / exact | 0.283 / 0.104 | 0.506 / 0.287 |

## Success bars (README 10.7, unchanged from 9.7)

| bar | result |
|---|---|
| citation validity = 1.0 (hard) | **met**: 2158/2158 template, 3700/3700 PHEE, 3080/3080 real candidates |
| replay bit-identical (hard) | **met**: inference 157/157, 18/18, 300/300 record hashes; training replay below |
| every negative control rejected (hard) | **met**: 95 controls, all as expected |
| template item span F1 >= 0.9 | **not met**: 0.8989 (498 tp, 16 fp, 96 fn) |
| template category right >= 0.85 of answered | met: 79 / 84 = 0.940 |
| PHEE `ae_mention` overlap F1 >= 0.6 | **not met**: 0.550 (recall 0.745, precision 0.436) |
| PHEE `drug_mention` overlap F1 >= 0.6 | met: 0.622 |

## What changed, and where it still fails (plainly)

1. **The nesting fix did what it was for.** `no_subject` abstentions fell from 60 to 11 of 157 template documents and
   template coverage of answerable cases from 0.48 to 0.84, at a slightly higher selective accuracy. Template
   mention F1 roughly doubled or quadrupled. The remaining template losses are 13 `key_fact_not_reported` (missed
   Q2 / Q5 sentences), 3 `no_subject`, 5 wrong categories from a missed item, and 1 answer on a document whose gold
   abstains (`no_subject`: v2 found a subject the gold does not have).
2. **PHEE improved a lot although the change does not touch PHEE's labels** (`ae_mention` 0.34 -> 0.55,
   `drug_mention` 0.29 -> 0.62). A plausible cause is the loss, not the data: in v1 every PHEE byte competed with the
   22 item classes in one softmax, and every template mention inside an item sentence was trained as an item byte,
   i.e. as "not a mention"; v2 removes both. This was not isolated by an ablation, so it is a hypothesis.
   `ae_mention` precision is still low (0.44): the model marks event-like phrases PHEE does not annotate.
3. **Item F1 misses 0.9 by 0.001.** Precision is high (0.97); recall is the problem (`rechallenge=not_done` 0.41,
   `prior_literature_reports` 0.48-0.52, `dechallenge=positive` 0.75). On validation the same checkpoint scored
   0.903, so the miss is within noise of the bar, but it is a miss.
4. **Still near zero recall**: `route`, `duration`, `dose=frequency`, `subject_disorder=subject`,
   `drug_mention=concomitant` / `therapeutic` on both template and PHEE test.
5. **Narrative-only Naranjo on real text still does not work**: 0 of 17 answered with the tables deleted (same as v1).
   The real tier's labels are printed table rows; the template tier's narrative items do not transfer to real prose.
6. **Real tier**: 18 test documents (one document = 5.6 points of coverage). v2 answers 11 (all right) and abstains on
   6: 2 `contradiction` (two admitted spans give different answers to one item), 4 `key_fact_not_reported`. v1 answered 12 with
   one wrong. Not distinguishable at this n.
7. **Risk-coverage is flat**: the case confidence (weakest admitted item score) is >= 0.9 for every answered case
   because the item threshold is 0.9; at tau 0.95 template coverage falls from 0.54 to 0.33 with risk 0.07 -> 0.08.
   The score does not rank correctness.

## Replay

* **Training:** one full run (the LLM inference job occupied cores 1-3, so a second full run would have had to share
  core 0). A separate process ran the same schedule (`train.py ... --stop-at 150`): its weights sha256
  `4c16c7ade1c587fca6edb587206a4c53c86620acd9e96f5739512657375f914a` and its batch-stream sha256 equal the full
  run's step-150 checkpoint, same code and data hashes (`results/repro_replay.json`, `bit_identical: true`). This
  covers 150 of 4,500 steps; it is not a full-run replay.
* **Inference:** a fresh extractor reproduces every record hash: template 157/157, real 18/18, PHEE 300/300.
* Three sample records (`results/samples/`) verify standalone with every anchor (weights, code, rulebook pins,
  thresholds, `--min-conf 0`, `--train-meta`): verdict line `VERIFIED`, exit 0.

## Verifier

`negative_controls.py`: **95 controls, all as expected** (v1: 76), plus the lying-producer case (its misquote and
unknown predicate are dropped by the gate; UNREPLAYED, exit 2). New in this round (LOW follow-ups of the round-2
reviews), each a control:

* `numerics` must be short (<= 200 chars) printable-ASCII strings (`numerics_value_*`, `numerics_not_an_object`);
* no `--train-meta` exits **4** unless `--allow-unpinned-training` (`no_train_meta_exits_4`,
  `forged_training_arch_without_anchor_exits_4`, `cli_missing_train_meta_exit_4`);
* `numerics` is known-excluded, so full anchors give a plain `VERIFIED` (`full_anchors_plain_verified`,
  `cli_full_anchors_plain_verified`);
* `--json` stdout is one JSON document (`cli_json_stdout_is_one_json_document`);
* `parse_float` refuses `1e400` (`overflow_*`, `cli_thresholds_1e400_rejected`);
* thresholds: bools, non-finite, strings and extra keys are refused (`thresholds_*`).

The report prints full 64-hex digests, the extractor's `code_sha256` / `weights_sha256` must be 64-hex, and the text
report escapes non-printable characters (the change made on `adj/106-extractor` for the benchmark content guard,
applied here unchanged). `i.locality` is WARN on the answered sample (no window free of admitted facts).
Not closed (as before): symmetric demo HMAC keys; the hash-matched rulebook runs in-process.

## Correction locality

Re-run on v2 with v1's protocol (`results/corrections.json`): pool of 413 held-out documents (295 template, 18 real,
100 PHEE), 9 disputed facts (6 template, 3 real; all `missing` items).

* Signed case-scoped override (`fact_set`): predicted radius 1 record, recomputed changed set = predicted in **9/9**,
  fixed 9/9, every other record bit-identical, 0 category regressions.
* Signed phrase rule (exact gold quote bytes): radius predicted from bytes alone (1 to 40 records), changed set =
  predicted in **9/9**, fixed 9/9; it fixed 11 other facts and broke none (2 other categories wrong-to-right, 0 right-to-wrong).
* Fine-tune (30 Adam steps, lr 3e-4, corrected window x8): fixes the target 9/9 but moves **372-408 of 412** other
  outputs, flips 20-77 other categories right-to-wrong (3-14 wrong-to-right), and fixes 8 of 50 same-phrase documents.
  Same caveat as v1: the recipe is aggressive for a model this small, but it has no predicted radius either way.
* Override signatures use the public demo HMAC keys (symmetric; they prove nothing about authorship).

## Concerns

* The template test split is in-distribution with the mined train phrases; selective accuracy 0.94 is not a
  real-text result. The real narrative-only result (0 / 17) is the honest real-text number.
* PHEE's gain is not explained by an ablation (see 2 above).
* v1 and v2 differ in two ways at once (label layers and template tier); the v1 row is v1's weights on the new tier's
  test documents, not a v1 retrained on the new tier.
* Training replay covers 150 steps, not the full 4,500.

## Reproduce

`./reproduce.sh WORKDIR` (one run + replay, about 2.5 h on a shared box; `./reproduce.sh WORKDIR two-runs` for two
full runs); unit tests `python -m unittest test_extractor` (45 tests); `ruff check` clean.

## Phase 2c: v2 + real-narrative silver spans (README section 12)

**Result: negative.** Adding the `real_silver` tier did not fix recall on real prose, and it made every other held-out
tier worse. v2 (`weights/extractor_v2_step4000.npz`) stays the extractor of record. Files: `results/silver/`
(`tables.md` is the full comparison).

**Data.** 84 CC BY reports (0 CC BY-SA). 82 of them are also `real_naranjo` documents, so this is mostly a second view
of the same reports, not new ones. They carry 345 silver item spans: 58 train / 11 validation / 15 test documents.
Qwen3-8B Q4_K_M ran locally for 6.11 h on the 87 planned documents, plus 0.20 h of smoke test. For the precision
sample (150 facts), cue classifier B confirms 78, says nothing on 64 and contradicts 8 (5.3 %). So precision is
between 0.52 and 0.95 by this check. Paraphrase makes the "silent" verdicts uninformative.

**Training.** `train_silver.py`, seed 0, 4,500 steps on one pinned core (90 min). The batch mix was fixed before the
run: template 12, PHEE 10, real 4 and silver 6. `adj106_core.py` is unchanged (sha256 `5d39b9ba...58ad`). The trainer's
sha256 is `f04b12e8f8e1a4cf7f1b07ed8fd2c000e195c6c378ba080b729ccf9547d5a412` at start and at end. A 150-step replay is
bit-identical: same weights and batches (`results/silver/repro_replay.json`). Validation selected step 4500 with
thresholds item 0.9 / other 0.4. The weights are `weights/silver/extractor_v2silver_step4500.npz`: file sha256
`f46bfc3c97c0f32d0df4c47a37a76f4721310f8c1686b14222a3604c8de6470d`, weights sha256
`8f4e6cf1265c934f94b6e7429159ddb10390ac08247daa895b8b53d1e6d8e191`.

The validation score was below v2's at every checkpoint, not just the selected one. At its best checkpoint:

| validation | v2 (step 4000) | v2+silver (step 4500) |
|---|---|---|
| template item F1 | 0.903 | 0.864 |
| real item F1 | 0.769 | 0.600 |
| PHEE other F1 | 0.517 | 0.363 |
| silver item F1 | 0.000 | 0.069 |

**Test (scored once, same documents).**

| tier | metric | v2 | v2+silver |
|---|---|---|---|
| template | item F1 (overlap) | 0.899 | 0.828 |
| template | category right / wrong / abstain | 79 / 5 / 16 | 52 / 6 / 42 |
| PHEE | ae_mention F1 / drug_mention F1 | 0.550 / 0.622 | 0.411 / 0.395 |
| real (tables kept) | item F1 | 0.815 | 0.667 |
| real (tables kept) | category right / wrong / abstain | 11 / 0 / 6 | 8 / 1 / 8 |
| real narrative only (18 docs) | item F1 | 0.000 | 0.031 |
| real narrative only | category answered | 0 of 17 | 0 of 17 |
| silver slice (15 docs, 69 spans) | item recall / precision (overlap) | 0.014 / 0.091 | 0.029 / 0.100 |
| silver slice | category answered | 0 of 15 | 0 of 15 |
| silver slice | docs with `temporal_sequence` / `alternative_causes` / `dechallenge` found | 2 / 1 / 2 | 4 / 2 / 4 |
| silver slice | rulebook total minus authors' (mean) | -6.07 | -5.60 |

**It memorised instead of generalising.** This shows in the precision sample, which asks whether the extractor
admits an overlapping span of the same class. v2+silver agrees with 82 of 104 train-split facts but only 4 of 46
validation/test facts. v2 agrees with 3 of 150.

**Benchmark dev diagnostic (run once, after selection and test, through section 11's split guard; not used for any
choice).**

| 52 dev cases | v2 | v2+silver |
|---|---|---|
| right / wrong / abstain | 0 / 1 / 51 | 1 / 1 / 50 |
| abstain reasons | key_fact_not_reported 51 | key_fact_not_reported 44, no_subject 6 |
| cases with `temporal_sequence` / `alternative_causes` | 4 / 9 | 4 / 8 |
| cases with `dechallenge` / `rechallenge` / `objective_evidence` | 5 / 1 / 1 | 21 / 4 / 2 |
| rulebook total minus authors' (mean, n 46) | -5.74 | -5.28 |

v2's row reproduces section 11's numbers. Silver training mostly taught dechallenge sentences, which are the
commonest silver class. It did not teach temporal sequence or alternative causes, and the new `no_subject`
abstentions mean it lost drug/event mentions (as on PHEE).

**Why, as far as the data shows** (hypotheses, untested):

1. 58 training documents is very little. Each silver document also has many evidence sentences that were never
   quoted (172 quotes were absent from the text, and unasked items are not labelled), and those are trained as
   layer-A `O`.
2. The shared encoder lost capacity for layer B: PHEE dropped by 0.14 to 0.23 F1 although its share of the batch
   fell only from 11 to 10 windows.
3. The real tier's narrative windows were removed for covered documents, and its share fell from 8 to 4.

A warm start from v2 or a lower silver weight might behave differently. Neither was tried: the mix was pre-registered
and not tuned.

**Reproduce:** `training/silver/reproduce.sh` (data), then `./reproduce_silver.sh WORKDIR [ARMS_DIR BENCH_XML]`.

## Phase 2d: warm-start / low-weight silver fine-tune (README section 13)

**Result: negative under the pre-registered stop rule.** None of the three fine-tunes improves silver validation item F1
by 0.05 while keeping the other validation tiers within their guard rails. So nothing was scored on test, the dev
diagnostic was skipped and no weights were committed. v2 (`weights/extractor_v2_step4000.npz`) stays the extractor of
record. **Recommendation, as pre-registered: phase 4 proceeds with v2.** Files: `results/silver2/` (`tables.md` has
every checkpoint).

**What was run.** Each run is a warm start from v2 (file sha256 `62a5a139...7e505`, checked before step 1), peak LR
2e-4 (one tenth of v2's peak, about v2's own LR at step 4000), 1,500 steps, seed 0, on one pinned core:

| config | mix (template / PHEE / real / silver) | silver layer-A `O` | train time |
|---|---|---|---|
| C1 | 12 / 10 / 4 / 6 | trained | 1,892 s |
| C2 | 12 / 10 / 8 / 2 | trained | 1,951 s |
| C3 | 12 / 10 / 8 / 2 | masked | 1,856 s |

That is 95 minutes of training, plus a 150-step replay of C1 (bit-identical: weights, batch stream, configuration, init,
data, code and trainer hashes) and a 20-step smoke run. `adj106_core.py` and `train_silver.py` are unchanged (sha256
`5d39b9ba...58ad` and `f04b12e8...5a412`).

**Validation** (thresholds tuned per checkpoint as in phase 2c). v2's reference is template 0.9032, real 0.7692,
PHEE 0.5175 and silver 0.0000. The guard rails are template >= 0.8832, real >= 0.7492 and PHEE >= 0.4875; the pass bar
is silver >= 0.05.

| config | template item F1 (range) | real item F1 (range) | PHEE other F1 (range) | silver item F1 (max) | checkpoints meeting every rail |
|---|---|---|---|---|---|
| C1 | 0.872 - 0.912 | 0.611 - 0.705 | 0.511 - 0.514 | 0.025 | 0 of 6 |
| C2 | 0.881 - 0.914 | 0.658 - 0.753 | 0.511 - 0.522 | 0.070 | 0 of 6 |
| C3 | 0.877 - 0.909 | 0.667 - 0.738 | 0.510 - 0.522 | 0.035 | 0 of 6 |

**What the numbers say** (descriptive; nothing was tuned on them):

1. **Hypothesis (a), warm start, fixes 2c's collapse but not real prose.** Template and PHEE validation stay close to v2
   at every checkpoint (2c from scratch fell to 0.864 and 0.363). Silver F1 barely moves: its maximum, 0.070 (C2 step
   250), is about what 2c reached (0.069). On a 38-span slice that is two or three spans.
2. **Real validation item F1 is the binding guard rail.** It is below v2 at all 18 checkpoints, by 0.017 to 0.159,
   and below its rail at 17. These are the authors' printed table rows (17 documents, 105 item facts). The likely
   causes are silver training on the same reports' narratives and the covered-document rule, which drops those
   reports' narrative windows from the real pool; this was not separated by an ablation. The loss is smaller with the
   real pool at 8 windows than at 4 (mean 0.700 for C2 and 0.706 for C3, against 0.665 for C1).
3. **Hypothesis (b), lower silver weight, keeps the other tiers closer but does not add silver recall.** C2 and C3
   beat C1 on real and template validation, but neither sustains a silver gain.
4. **The C3 `O` mask did not raise silver recall** (max 0.035). It removed 765,247 layer-A `O` bytes from the silver
   pool. Hypothesis 1 (unquoted evidence trained as `O`) is therefore not supported as the main obstacle at this data
   size.
5. **Silver F1 is non-zero only where the pooled item threshold came out at 0.8.** At 0.9, the threshold v2 uses and
   the most common pick, no checkpoint admits a correct silver validation span. Template validation dominates the
   pooled tuning, so silver spans with lower confidence are withheld. This is an observation about the selection rule,
   which was kept as registered; it is not a reason to re-tune.

**Conclusion.** With 58 training documents, the silver tier cannot teach v2 where Naranjo evidence sits in real prose,
whether trained from scratch (2c), from a warm start, at lower weight, or with unquoted text unlabelled. The extractor's
real-narrative recall needs more or different training text, not another mix of this tier. That is outside phase 2d.

**Reproduce:** `./reproduce_silver2.sh WORKDIR [BENCH_XML]`. It stops after the replay on a negative verdict. Unit
tests: `python -m unittest test_silver2` (20 tests).
