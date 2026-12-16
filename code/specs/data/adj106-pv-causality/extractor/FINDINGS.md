# ADJ106 phase 2: provenance-aware PV extractor: findings

Everything below is generated from `results/*.json` (full tables: `results/tables.md`). Held-out
**test** splits, weights = checkpoint step 4000 selected on **validation** (thresholds tuned on
validation). Trained on `phee` + the **mined** `template` tier (sha256 `d910a224...`) +
`real_naranjo`, nothing else. An earlier run on the previous hand-written template tier was discarded
(superseded by the owner's rule) and none of its numbers are reported. The benchmark directory was not read.

Training data sha256 (`results/train_meta.json`): phee_train `dd9f24c7...`, phee_validation `faa7b962...`,
phee_test `31f6dae4...`, real_naranjo `f115b160...`, template `d910a224a863b96f7309bda592cfbfd6ce53554419dc2641abbdd796280a6cbf`.
Weights `6531b7ba28a801c6...` (2.7 MB, `weights/extractor_step4000.npz`). Code sha256 `bc0c151a...`, identical at
the start and end of training (recorded as `code_sha256` and `code_sha256_at_end`).

## Model and cost

* 677,707 parameters (D=128, 3 layers, 4 heads, FFN 512, byte vocabulary, 75 labels), byte-window tagger, pointer-only.
* Training: 4,500 steps, batch 32 windows (13 template / 11 PHEE / 8 real), 5,934 s wall (99 min) per run on a shared,
  heavily loaded box, one pinned core, nice 10; two identical runs were made concurrently for the replay test.
* Inference, cold cache, one core, model + decode + gate + rulebook: PHEE 10 ms/doc (133 B), template 39 ms/doc
  (865 B), real 621 ms/doc (14.6 KB, about 43 ms/KB). Peak RSS of the evaluation process 350 MB.

## Headline results (test)

| tier | what | result |
|---|---|---|
| template (157 docs; 100 gold-answerable) | Naranjo item accuracy (dk = not reported) | 0.935 (recall on gold yes/no 0.815, precision 0.991) |
| | category right / wrong / abstain on gold-answerable | **48 / 3 / 49** (selective accuracy 0.941, coverage 0.51) |
| | gold-abstain cases: correct abstain / false answer | 57 / 0 |
| | item-span micro-F1 overlap / all-class micro exact F1 | 0.879 / 0.358 |
| real_naranjo (18 docs; 17 gold-answerable) | item accuracy | 0.825 (recall 0.774, precision 0.923) |
| | category right / wrong / abstain | **11 / 1 / 5** (selective accuracy 0.917, coverage 0.706); gold abstain: 1/0 |
| | item-span micro-F1 overlap / exact | 0.794 / 0.766 |
| real narrative only (tables deleted) | category right / wrong / abstain | **0 / 0 / 17** (everything abstains, key facts not reported); item accuracy 0.341, recall on yes/no 0.118 |
| phee (968 docs) | non-item micro-F1 overlap / exact | 0.283 / 0.104 |

Citation validity (emitted candidates before the gate): 1.0000 on every tier (phee 5008/5008, real 6724/6724,
template 1819/1819); it holds by construction (spans are byte positions) and was measured, not assumed.

## Where it fails (plainly)

1. **Mention and link extraction is poor.** Template `drug_mention=suspect` overlap-F1 0.255, `ae_mention` 0.286,
   `drug_ae_link=present` 0.254; PHEE `ae_mention` 0.338 (recall 0.75, precision 0.22), `drug_mention` 0.295. The stated bars
   (PHEE ae/drug overlap-F1 >= 0.6; template item-F1 >= 0.9) are **not met** (template item-F1 0.879).
   `route`, `duration`, `time_to_onset`, `dose=frequency`, `subject_disorder=subject` have recall near 0 on test.
   Causes I can name: a 0.68 M-parameter byte model; 4,500 steps; PHEE's span conventions are loose (exact F1 is far below overlap F1);
   and the single-layer tagger cannot represent nesting.
2. **Nesting.** The mined template tier nests drug and event names inside item sentences. With one label per byte
   items win the priority, so 7,351 gold template-train facts (mostly `drug_mention=suspect`) are dropped from training
   and from the resolved test gold. Consequence: 60 of 157 template test documents abstain `no_subject` (38 of them on
   documents the gold can answer); this, not the Naranjo items, is the largest source of lost coverage. A two-layer
   tagger (items / everything else) is the obvious fix and was not done (a further ~100 min retrain).
3. **Narrative-only Naranjo on real text: it does not work.** On the real test documents with the Naranjo table
   deleted, the extractor answers 0 of 17 (all `key_fact_not_reported`). The real tier's labels are the printed table
   rows; the model learned to read a table, not to infer dechallenge from prose (the template tier carries the
   narrative-form items, and it does not transfer to real prose). Rare values are essentially absent from training and test
   (`temporal_sequence=incompatible`, `dechallenge=negative`, `placebo`, `drug_level` have 0-4 test instances; mined
   template has no `doubtful` cases), so per-item numbers for those items are not informative.
4. **Real tier is 18 test documents**: every real number has a wide interval (one document is 5.6 points of coverage).
   Four of the five real abstentions are `contradiction` (the model fires on both the table and a prose mention).
5. Risk-coverage is flat: confidence (weakest admitted item span score) separates little below 0.9 because thresholds
   were tuned at 0.9 on validation; at tau 0.95 template coverage falls 0.32 -> 0.20 with risk 0.06 -> 0.10 (risk does not improve).
   The score is a poor ranker of correctness here.
6. Error split: the rulebook on gold facts is the ceiling by definition (it reproduces the gold category and, on real
   documents, the authors' printed category for all answerable documents; `rulebook_vs_authors` in `test.json`).
   All template failures are extraction: 38 `no_subject`, 11 `key_fact_not_reported` (missed Q2/Q5), 1 spurious contradiction,
   3 wrong category from a missed item. Real: 4 contradiction, 1 missed key fact, 1 missed item. Rulebook error: none observed.

## Replay

* Inference: re-running from a fresh extractor reproduces every record hash: template 157/157, real 18/18, PHEE 300/300.
* Training: two full runs (seed 0, 4,500 steps, concurrent, separate processes, `--xla_cpu_multi_thread_eigen=false`)
  have **bit-identical weights at all 9 checkpoints** and the same final sha256 `f5debf61...` (`results/repro_full.json`).
  Reproducing the *selected* weights hash needs only the step-4000 checkpoint of the same run (`6531b7ba...`).
* Short runs (150 steps, 3 cores): default multi-threaded XLA flags also came out identical twice and equal to the deterministic
  flags, so this experiment does NOT show what the flags buy; ADJ103 saw divergence, I did not reproduce it here.
* Caveat: `snap_and_trim` (inference only) was fixed in the first, discarded training attempt after launch; for the reported
  runs the code was frozen before launch and `code_sha256` equals `code_sha256_at_end`.

## Verifier

`verify_record.py` re-checks a record from the input bytes, the weights and the rulebook alone (self hash, input hash, artifact hashes,
vocabulary + strict span check on every fact, gate re-run incl. signed overrides, contradiction, rulebook recomputation, model replay,
edit-locality). `negative_controls.py`: **36 controls, all as expected** (34 tampering controls rejected, 2 untampered verified): shifted/changed/out-of-range/boolean/negative spans,
out-of-vocabulary predicate/value/polarity, admitted contradiction, deleted key fact, flipped/removed/added abstention, edited score or
item answer, edited input, record for another document, perturbed weights, other-checkpoint weights, modified rulebook file, forged
code/pipeline/rulebook/weights hashes, forged and unknown-signer overrides, malformed records. A lying *producer* (misquote, unknown
predicate) is dropped by the gate and the resulting record verifies. Not covered by a negative control: the locality check (`i`) has
only a positive control (unit test); the sample record in `results/samples` has no free window so it prints WARN.

## Correction locality (pool 413 held-out docs; 9 disputed facts: 6 template, 3 real)

* Signed override, case-scoped (`fact_set`, input sha + span): predicted radius 1 record, recomputed changed set = predicted set in
  **9/9**, fixed 9/9, all 412 other records bit-identical, 0 category regressions.
* Signed phrase rule (exact gold quote bytes): radius predicted from bytes alone (1 to 19 records), changed set = predicted in **9/9**,
  fixed 9/9; it fixed 1 other fact and broke none.
* Fine-tune (30 Adam steps, lr 3e-4, corrected window x8, ADJ103 recipe): fixes the target 9/9 but moves **378-409 of 412** other
  outputs, flips 18-86 other categories right-to-wrong (and 5-47 wrong-to-right), and fixes 0 of the same-phrase documents (0/24).
  Caveat: the recipe is aggressive on a model this small and the threshold-based abstentions amplify tiny score moves; a gentler
  schedule would move less, but it has no predicted radius either way.
* Override signatures use the public demo HMAC keys (symmetric; they prove nothing about authorship; the verifier says WARN).

## Concerns

* The headline category numbers (48/3/49, 11/1/5) are dominated by abstention. Coverage on template is held down by the mention
  weakness and nesting, not by the Naranjo logic.
* The mined template test split is in-distribution with the mined train phrases; do not read 0.94 selective accuracy as a real-text result.
* Real-tier gold depends on subject facts I added (no mention labels exist); gold abstains on 1 of 18.
* `drug_ae_link` has no `args`; the rulebook only needs its existence and polarity.
* Training time is 99 min wall for one run on a loaded box (about 2 h counting the two concurrent replicas); the discarded earlier run is not counted.

## Reproduce

`./reproduce.sh WORKDIR` (about 2 h on a shared 4-core box); unit tests: `python -m unittest test_extractor` (24 tests); `ruff check` clean.
