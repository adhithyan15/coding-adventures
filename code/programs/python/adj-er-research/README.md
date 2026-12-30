# Synthetic emergency department intake experiment

This pilot studies one encounter at ED arrival. Short intake notes make it possible to isolate routing, byte extraction, and execution errors. A later hospital handoff study can introduce multiple authors, changing observations, and pending work. The triage model in this experiment dispatches readers. Clinical triage acuity and care decisions are outside the study. [Emergency Severity Index handbook](https://d1w2w5dpazlk1u.cloudfront.net/ENA/pdf/729e51c2-2e61-4a39-ba83-441d729c71d1.pdf), [AHRQ handoff primer](https://psnet.ahrq.gov/primer/handoffs).

## Train and run on CPU

Run from `code/programs/python/adj-er-research` with Python 3.12 and uv. Use a trusted Rust `adj-lang-cli` executable. The original run used [revision 153ddb1](https://github.com/adhithyan15/coding-adventures/tree/153ddb14f32e057d6f71bb45a67d33c54ace94c4/code/packages/rust/adj-lang-cli). Set `ADJ_LANG_CLI` to its absolute path before running BUILD to include native replay tests.

```sh
export ADJ_LANG_CLI=/absolute/path/to/adj-lang-cli
bash -e BUILD
export PYTHONPATH="src:../../../packages/python/multi-directed-graph/src:../../../packages/python/neural-network/src:../../../packages/python/neural-graph-vm/src"
.venv/bin/python -m adj_er_research.train
.venv/bin/python -m adj_er_research.adj --adj-cli "$ADJ_LANG_CLI" demo \
  --limits 1 4 --output run/demo
.venv/bin/python -m adj_er_research.evaluate_adj --adj-cli "$ADJ_LANG_CLI" \
  --output run/adj_metrics.json
```

BUILD creates a fresh local `.venv`, runs a VM smoke test and a reduced training experiment, then checks the source with Ruff. It uses local sibling packages. The VM loader checks all four source hashes against [the pinned NN58 revision](https://github.com/adhithyan15/coding-adventures/tree/cd25f1c959038d253d99e8a5962073ce7cfae4cd/code/packages/python/neural-graph-vm). For a standalone checkout without those siblings, use the explicit installer in a clean Python 3.12 environment. This is the only command that downloads VM sources.

```sh
PYTHONPATH=src python -m adj_er_research.install_vm
export PYTHONPATH="src:.vm-source"
python -m adj_er_research.vm_head
python -m adj_er_research.train
```

This ER experiment uses the pinned scalar NN58 Neural VM for affine forward and backward passes, loss, and every SGD update in 34 heads. Host code counts class-conditional byte n-grams, derives one scalar per head, selects samples, and chooses thresholds on DEV. Each fit checks the exported coefficients against a restored VM checkpoint. At inference the CPU evaluates the exported affine scores. A router stays resident and four independent JSON weight files page in under an LRU cap. The researchers can replace the readers while retaining the same ADJ programs and evaluation harness. [Neural VM head](src/adj_er_research/vm_head.py), [training](src/adj_er_research/train.py), [pool](src/adj_er_research/pool.py).

## Replay and test missing evidence

Each demo request emits the original UTF-8 text, `evidence.json` with source hashes and spans, the executable `case.adj`, and native proof steps. The Python bridge compiles inferred observations into `finding(field, value)` relations. The official Rust CLI derives the research hypotheses, uncertainties, and evidence requests. Each inference is over one synthetic encounter.

```sh
.venv/bin/python -m adj_er_research.adj --adj-cli "$ADJ_LANG_CLI" counterfactual \
  --output run/counterfactual
.venv/bin/python -m adj_er_research.adj --adj-cli "$ADJ_LANG_CLI" replay \
  run/counterfactual/before/case.adj
.venv/bin/python -m adj_er_research.adj --adj-cli "$ADJ_LANG_CLI" sensitivity \
  run/counterfactual/before --output run/alternatives
```

The control starts with a cited confusion finding. ADJ reports `missing_glucose` and `document_glucose`. Adding the synthetic low-glucose finding from a second cited source yields `possible_hypoglycemia` and clears the glucose gap. Sensitivity tests each definite value for the unresolved field in a separate saved program and reports which assumptions change the hypothesis set. The original case stays as an audit record and each hypothetical input is labeled `assumption.txt`. These commands use zero model calls. The clinical labels are experimental hypotheses. The follow-ups request missing documentation and support synthetic evaluation. [Rulebook and clinical sources](src/adj_er_research/rules/README.md).

## Pilot results

Default generation creates 48,000 TRAIN, 4,000 DEV and 8,000 TEST notes across 15 scenario families. The splits use disjoint evidence phrases and separate layout variants. Within-split combinations repeat. The run had 36,753 distinct TRAIN, 3,359 distinct DEV and 6,216 distinct TEST texts. Scenarios are shared across splits. All inputs were generated for this project. The dataset uses a narrow grammar with one evidence phrase per candidate fragment and occasional history and family distractors.

Native arm64 macOS on the M2 Max ran 557,056 NN58 optimizer updates. Generating the data, fitting the five models, and scoring both routing policies took 40.8 seconds with Python 3.12.13 and NumPy 2.2.6. An independent repeat matched the SHA-256 hashes of all three splits, all five weight files, and the metrics file.

| TEST metric | Learned routing | Always run all four |
| --- | ---: | ---: |
| Expert calls | 19,973 | 32,000 |
| Exact finding and byte-span sets | 314/8,000 | 0/8,000 |
| Exact ADJ hypothesis sets | 5,800/8,000 | 5,800/8,000 |
| Exact ADJ hypothesis, uncertainty, and follow-up sets | 499/8,000 | 77/8,000 |
| Notes with any extra hypothesis | 226 | 226 |

The native ADJ target is the same frozen rulebook fed the gold synthetic findings. Evaluation reused output label sets for identical semantic findings across notes. It executed 326 distinct native ADJ inputs. Separately, nine fresh demo executions checked citation provenance with the original byte spans. The rule harness passed 35 targeted cases. The independent stress oracle matched 144 executions and 1,404 proofs across both fact orders. No interpreter bug was found in these probes.

This run identifies the readers as the bottleneck. Learned routing saved 37.6% of expert calls and matched the always-all run on exact positive findings and the count of exact hypothesis sets. Even so, the learned route produced 17,937 extra or incorrect findings across TEST. A citation can point to the bytes the model read while the finding itself is wrong. Historical mentions, explicit uncertainty, and handwritten abbreviations remain hard for the current feature representation. These results measure agreement on synthetic cases. They provide no estimate of diagnostic performance on real ED notes.

The [extraction metrics](baseline/metrics.json) and [ADJ agreement metrics](baseline/adj_metrics.json) record the original run. This port computes DEV thresholds with a standard-library sort over complete score groups. An optional test checks parity with the original NumPy implementation when NumPy is installed. Generated splits, weights and fresh reports stay under `run/`. The wheel includes the rulebook and code only.

## Scope and limits

Use trusted working directories, interpreter binaries and experiment inputs. The application reads and writes native files, invokes the selected CLI and verifies source hashes. These checks provide reproducibility and do not isolate the process. All encounters are synthetic. Do not use this program for patient care.

## Selective reader comparison

Use the same NN58 weights and original corpus. Fit the overlay on DEV before evaluating TEST.

```sh
adj-er-calibrate --model-root run --dev run/dev.jsonl \
  --output-dir run/selective --test-to-copy run/test.jsonl
adj-er-evaluate --model-dir run/selective/model --adj-cli "$ADJ_LANG_CLI" \
  --output run/selective/test-adj.json
```

DEV selected minimum reliability 0.50 and winner margin 0.45. The decoder retained 7,849 exact findings against 7,066 for the baseline on 4,000 DEV notes. It pages the same five model files and retains only scalar scores between specialist loads. [Frozen selection](baseline/selective_dev.json).

| Metric on 8,000 TEST notes using learned routing | Baseline | Selective |
| --- | ---: | ---: |
| Findings outside gold | 17,937 | 4,072 |
| Missed gold findings | 15,440 | 17,555 |
| Exact finding and span sets | 314 | 1,102 |
| Exact ADJ hypothesis, uncertainty, and follow-up sets | 499 | 1,645 |
| Notes with an extra hypothesis | 226 | 102 |

The selective decoder reduced extra findings but missed more gold findings on TEST. Its DEV recall improvement did not carry over to the held-out wording. This comparison uses the same previously scored pilot TEST split. A single post-selection runtime smoke read one TEST row before aggregate scoring and did not change the overlay. [Aggregate selective TEST results](baseline/selective_adj_metrics.json).

## Independent challenge and temporal corrections

The independent author froze 40 encounters across mixed findings, negation and uncertainty, attribution, contradictions, and distractor-only before either model scored the challenge. The raw authored cases remain local. [Frozen manifest](baseline/challenge_manifest.json).

| Learned-route result | Baseline | Selective |
| --- | ---: | ---: |
| Exact finding sets | 2/40 | 4/40 |
| Exact native ADJ output | 2/40 | 7/40 |
| Extra findings | 78 | 20 |
| Missed findings | 81 | 87 |

Neither reader produced an exact finding set on any of the eight mixed, attribution, or contradiction cases per group. This small challenge measures synthetic failure modes. [Aggregate challenge results](baseline/challenge_results.json).

The temporal probe adds explicit same-field corrections within an encounter. ADJ retains the cited originals and excludes superseded reports from active findings. Four typed correction cases changed the hypothesis set with zero model calls. Unlinked contradictory findings still trigger uncertainty. The correction link comes from authored case metadata.

```sh
adj-er-evaluate --model-dir run/selective/model --adj-cli "$ADJ_LANG_CLI" \
  --data study/challenge.jsonl --expected-sha256 a6634af65725854c4e96dabd03d060346af7353fdb003df12a908c2365e7b9cf
adj-er-temporal --cases study/temporal.json --adj-cli "$ADJ_LANG_CLI" --output run/temporal
```

## Error-driven training round

DEV errors motivated 36,000 additional TRAIN notes with matched symptom polarity, contextual lookalikes, and mixed findings. The augmented TRAIN split has 84,000 rows. No augmented evidence phrase matched a normalized DEV, TEST, challenge, or audit phrase. These notes are generated from the checked-in curriculum with fixed seed 731941.

```sh
adj-er-train --extra-train 36000 --skip-test --output run/curriculum
adj-er-calibrate --model-root run/curriculum --dev run/dev.jsonl \
  --output-dir run/curriculum-selective --test-to-copy run/test.jsonl
```

The refit kept the same 557,056 NN58 update budget. The run took 59 seconds on the M2 Max. DEV exact-finding F1 rose from 0.741 to 0.774, selecting the augmented stack before scoring the independent audit. [DEV freeze](baseline/curriculum_dev.json), [independent audit manifest](baseline/curriculum_audit_manifest.json).

| Learned-routing comparison | Previous selective | Augmented selective |
| --- | ---: | ---: |
| Reused 8,000-note TEST exact ADJ output | 1,645 | 1,794 |
| Reused TEST extra findings | 4,072 | 4,670 |
| Reused TEST missed findings | 17,555 | 16,638 |
| Reused TEST notes with an extra hypothesis | 102 | 348 |
| First-pass 32-note audit exact ADJ output | 12 | 13 |
| First-pass audit extra findings | 7 | 3 |
| First-pass audit missed findings | 28 | 32 |
| First-pass audit expert calls | 41 | 21 |

On the reused TEST, added data recovered 809 exact chest-pressure-present findings and 804 dyspnea-absent findings from zero. Confusion-present and dyspnea-uncertain remained at zero, and exact sweating-present findings fell from 814 to zero. The audit's symptom routing recall fell from 15/16 to 4/16. A separate control reused the original router and the augmented readers, calibrating again on DEV before replaying the already observed audit. It restored symptom recall to 15/16 and reached 14/32 exact ADJ outputs at 41 expert calls. The control is exploratory. [Aggregate results](baseline/curriculum_results.json).

To reproduce the control, copy the four augmented expert JSON files to a new run directory, copy the original `router.json` into that directory, then run `adj-er-calibrate` against the same DEV split.

## Stage a local release

From the research package, pass the exact run directories used for training and
selection, the frozen synthetic challenge and audit, and approved aggregate
result files. Choose an empty output directory outside the input directories.

```sh
PYTHONPATH=src python -m adj_er_research.release \
  --baseline-run run --curriculum-run run/curriculum \
  --selective-model run/curriculum-selective/model \
  --challenge-folder study/challenge --audit-folder study/audit \
  --source-package src/adj_er_research \
  --study-result baseline/curriculum_results.json --output-dir release-staging
```

The Hugging Face model directory contains the live CPU reader, five weight
pages, the overlay, source, synthetic examples, and a model card. The dataset
directory maps the original and augmented TRAIN rows to explicit
configurations with shared frozen evaluation splits. The Zenodo tarball
includes the baseline and selected pages, splits, source snapshot, aggregate
results, and SHA-256 manifests. Tarball metadata is normalized and the
packager checks archive contents against the staged files.

```sh
cd release-staging/huggingface/model
python -I -S -B offline_replay.py --model-dir . --input examples.jsonl \
  --output trace.jsonl --adj-cli "$ADJ_LANG_CLI" --evidence-dir evidence \
  --resident-limit 1
```

Use the pinned Rust CLI to execute and record ADJ proof queries. Omitting
the CLI and evidence arguments runs the reader with only the Python standard
library. The original release candidate was staged and checked on arm64
macOS on an M2 Max with Python 3.12.

## Targeted refit and span boundary control

The next 36,000 TRAIN notes contrast present, absent, and uncertain mentions
with history and attribution. Across the three curriculum rounds there are
120,000 TRAIN notes. The refit updates three NN58 symptom heads in 49,152
optimizer steps. The original router, nine other symptom heads, and the
three remaining expert pages stay fixed.

```sh
python -m adj_er_research.refine --base run/original-router-selective/model \
  --train run/curriculum/train.jsonl --dev run/dev.jsonl --out run/target-refit
python -m adj_er_research.refine_dev --base run/original-router-selective/model \
  --candidate run/target-refit/model --dev run/dev.jsonl --cli "$ADJ_LANG_CLI"
python -m adj_er_research.assertion_stress run/span-dev.jsonl
```

The comparison guard is enabled by copying the refit model directory and
setting `"assertion_guard": 1` in the copy's `selective.json`. With that
copy at `run/span-guard`, run the following check.

```sh
python -m adj_er_research.assertion_dev --base run/target-refit/model \
  --model run/span-guard --dev run/dev.jsonl --stress run/span-dev.jsonl \
  --cli "$ADJ_LANG_CLI"
```

The guard can propose embedded byte spans and block contextual lookalikes.
The JSON trace identifies findings supplied by the explicit assertion
patterns. The router and every NN58 coefficient match the refit. The symbolic
guard runs in the reader after paging. Native ADJ executes the final rulebook
and emits the proofs.

| Learned routing | Prior frozen router | Three-head refit | Symbolic guard |
| --- | ---: | ---: | ---: |
| Original DEV exact native ADJ agreement, 4,000 notes | 1,695 | 2,157 | 2,429 |
| Reused TEST exact native ADJ agreement, 8,000 notes | 1,859 | 1,661 | 3,121 |
| Reused TEST notes with an extra hypothesis | 348 | 348 | 0 |
| Independent 56-note audit exact native ADJ agreement | 13 | 14 | 19 |
| Independent audit missed findings | 110 | 110 | 101 |

The refit matched all 1,066 uncertain-dyspnea spans on reused TEST. It also
lost 814 sweating spans and lowered overall TEST agreement. Before guard
evaluation, the delimiter stage could represent 85 of 135 gold spans on the
56-note audit, including zero of nine confusion-present spans. The guard
matched ten of sixteen sweating spans there and still missed all nine
confusion-present spans. On the 528 boundary stress DEV notes whose gold
phrases were absent from prior TRAIN and DEV, target F1 rose from 0.178
to 0.828. [Frozen aggregate comparisons](baseline/span_refinement_results.json).

## Learned assertion architecture

The second option uses a 524-input, 64-hidden-unit classifier with four
outputs and 33,860 trainable parameters. It shares the symbolic proposal
stage, then scores candidate spans using hashed byte features and assertion
context features. The MLP trains on sampled TRAIN clauses and scoped hard
negatives. DEV compares an unweighted fit with balanced loss and feature
masking. NumPy Adam trained the MLP on CPU in 3.02 seconds including
preparation and export. The other weights use the earlier Neural VM fit.

```sh
uv pip install "numpy==2.2.6"
VECLIB_MAXIMUM_THREADS=2 python -m adj_er_research.train_assertion --balanced \
  --train run/curriculum/train.jsonl --contrast run/target-refit/contrast.jsonl \
  --base run/target-refit/model --output run/paged-assertion
```

Inference uses Python alone. Loading the symptom page loads the MLP matrix.
Eviction releases that matrix, leaving only scalar scores and citation offsets
for the current request. The paged export reproduced the same 4,579 inference
traces and native DEV report as the initial comparison layout.

| Measure | NN58 refit | Symbolic guard | Learned MLP |
| --- | ---: | ---: | ---: |
| Target span F1, 528 phrase-disjoint stress DEV notes | 0.178 | 0.828 | 0.922 |
| Exact native ADJ, 528 stress DEV notes | 212 | 271 | 288 |
| Exact native ADJ, 56-note independent audit | 14 | 19 | 20 |
| Exact native ADJ, reused 8,000-note TEST | 1,661 | 3,121 | 2,726 |

A separately frozen 90-note prose audit exposed a broader failure. All three
readers found zero of 184 exact evidence spans even when all four pages
ran on every input. Learned routing called just 27 experts across that set.
The two failures motivate separate work on prose routing and evidence
boundaries. [Frozen aggregate comparisons](baseline/learned_assertion_results.json).

## External NEISS reader stress probe

`adj_er_research.neiss` runs an aggregate-only out-of-distribution activation,
paging, and UTF-8 citation-integrity probe over a local CPSC NEISS 2024 TSV. It
samples a deterministic random cohort and a disjoint literal-cue cohort. Cue
matches are selection proxies only, not field-level clinical labels; the report
does not classify any finding as a true or false positive. Narrative text,
record identifiers, and selected rows are never written to the report.

NEISS is a consumer-product injury surveillance sample, and its public narrative
comments are brief coded summaries rather than complete ED notes. This limits
its use for reader stress checks and makes it unsuitable as clinical ground
truth. See the [CPSC NEISS overview](https://www.cpsc.gov/Research--Statistics/NEISS-Injury-Data)
and [2024 coding manual](https://www.cpsc.gov/s3fs-public/January-2024-NEISS-CPSC-only-Coding-Manual.pdf).

```sh
PYTHONPATH=src python -m adj_er_research.neiss --tsv /path/to/neiss2024.tsv \
  --model baseline=run --model selective=run/curriculum-selective/model \
  --output study/neiss-aggregate.json
```

The frozen 512-record random cohort produced 131 findings for baseline
and zero for P3 selective. The separately sampled 512 cue-proxy records
produced 60 and one. The symbolic guard and paged MLP produced different
activation counts on the same cohorts. All emitted evidence spans passed
the UTF-8 byte and bounds checks. [Aggregate results](baseline/neiss_results.json).

## Prose routing and span readers

Run from this package with the local NN58 dependencies on `PYTHONPATH` as
above. The optional architecture training dependency is NumPy 2.2.6.

```sh
VECLIB_MAXIMUM_THREADS=2 python -m adj_er_research.reproduce --output run/rebuilt
```

The pipeline creates the original and targeted TRAIN splits, trains the
compact stack, renders 12,000 additional prose variants from 84,000
synthetic TRAIN notes, trains the prose models, and exports six JSON files
under `run/rebuilt/model`. It does not score TEST before exporting. The
prose router adds 196,732 parameters and took 11.67 seconds to train on CPU
in the integrated run. Four independent prose MLPs add 46,354 parameters
and took 17.13 seconds to generate and fit in the initial run. The runtime
uses sentence segmentation to switch both routing and extraction on prose.
The legacy and prose expert weights live together in each on-demand page.
Native ADJ still executes the same byte-cited rulebook.

On 4,000 independently rendered prose DEV notes, the hybrid router reached
96.18% recall and 90.42% precision. The original router with the same
sentence segmentation reached 91.67% recall and 83.08% precision. The
prose span classifiers reached 0.895 exact-span F1 with the new router.
The prose DEV uses 60 distinct evidence phrases and includes handcrafted
cue and historical context filters.

| Frozen 90-note prose audit | Compact learned | Prose learned | Prose always all |
| --- | ---: | ---: | ---: |
| Recovered exact evidence spans | 0 | 32 | 55 |
| Extra or incorrect evidence spans | 0 | 45 | 79 |
| Exact native ADJ outputs | 20 | 35 | 44 |
| Expert calls | 27 | 57 | 360 |

No architecture recovered a complete exact finding set on this audit.
The hybrid saved 84.2% of expert calls versus always all, missing 23
additional gold spans. Its NEISS random and cue-proxy cohorts yielded 32
and 237 findings. Every citation passed the structural UTF-8 check.
Review activation on real notes independently of exact synthetic agreement.
The combined JSON pages and config total 12.70 MB. [Aggregate routing, span,
native ADJ and external stress results](baseline/prose_results.json).

## Rebuild the hybrid release

Use `run/rebuilt/baseline` for the original split. Stage the six JSON files
from `run/rebuilt/model` and the complete synthetic `run/rebuilt/train.jsonl`
together in `run/rebuilt/release-input` for the packager's curriculum input.
Use the frozen 90-note prose audit and the independent challenge. The
packager checks every synthetic evidence span, the audit digest, and the
byte-identical TRAIN prefix and page hashes. Only the enumerated aggregate
metrics pass through to the release. Use `--examples-jsonl` to add a small
synthetic paging sequence without exposing the study's sample selection.

The exported replay command works from a directory containing the model
bundle with Python 3.12 and the offline native CLI. Reuse the same input
with a resident limit of one and two and compare the `cache_events`,
`facts`, and `results` fields. A page hit changes observed memory traffic
while the ADJ results and cited source bytes stay identical.

## Optional attribution gate for enclosed evidence

The auxiliary readers learn exact evidence inside paired quote or parenthesis
marks. Their training includes current, historical, and administrative
mentions. A separate sparse scope model reads the text on both sides of
the delimiter. Matched synthetic pairs use the same evidence phrase for
current-patient, caregiver, historical, hypothetical, administrative, and
corrected contexts. The scope model selects its threshold on DEV before the
verification cohorts.

The experimental export holds the scope gate with the selective settings
and puts each auxiliary classifier in its corresponding paged expert file.
The wrapper uses the router's existing decisions and scores a page's
surviving enclosed candidates while the page is resident. Native ADJ uses
the same rulebook and exact byte offsets.

After running the standard `reproduce` command above:

```sh
VECLIB_MAXIMUM_THREADS=2 python -m adj_er_research.train_enclosed \
  --train run/rebuilt/baseline/train.jsonl \
  --curriculum run/rebuilt/curriculum/train.jsonl \
  --dev run/rebuilt/baseline/dev.jsonl --base run/rebuilt/model \
  --output run/enclosed-attribution
```

The optional export is `run/enclosed-attribution/model`. It uses the same
six-file convention. Training selects the scope threshold on matched DEV
contexts and keeps the independently evaluated enclosed confidence threshold
at 0.97. The experiment uses NumPy only in training.

| Frozen 64-note paired attribution audit, learned routing | Existing release | Enclosure only | Enclosure with scope gate |
| --- | ---: | ---: | ---: |
| Exact gold spans | 0/32 | 6/32 | 6/32 |
| Findings on out-of-scope notes | 0 | 11 | 0 |
| Exact native ADJ outputs | 43/64 | 37/64 | 46/64 |
| Expert calls | 41 | 41 | 41 |

With all pages forced, the scope gate kept all 19 exact spans that the
enclosure reader recovered and removed 18 out-of-scope findings. On the
separate quoted-decoy control, the gate restored the release's 19 findings
inside decoys and 71/96 exact native ADJ outputs. Three incorrect facts
remain on the paired current-patient notes under learned routing. These
are synthetic agreement measurements from a small independent audit.
[Aggregate attribution results](baseline/attribution_results.json).

## Optional prose span repair

The version-one profile adds a 64-unit NumPy head to each expert's existing
page. The router and compact reader use the existing dispatch path. With
prose dispatch, each expert scores the original UTF-8 source while its
complete page is resident. The added head can refine a nested locator when
the field and state agree and can add a finding for a missing field. The
decoder considers only usable proposals and jointly selects non-overlapping
citations with at most one change per field. It maximizes the combined score
above the configured threshold. Native ADJ still derives conclusions and
uncertainty from the resulting evidence.

Use the existing architecture extra for NumPy 2.2.6. A prepared model
directory has its usual JSON pages plus inline.json and the four NPZ files
under inline-experts. The version-one configuration records threshold 2.0,
label margin 1.0, and a SHA-256 digest per expert file. Both weight files for
an expert enter and leave the same resident cache slot.

Rebuild the four pages from the exact local training recipe supplied with the
synthetic release.

```sh
PYTHONPATH=src python -m adj_er_research.train_inline \
  --train /path/to/recipe-train.jsonl --out run/span-repair-training
```

Run the prepared profile with the pinned native CLI.

```sh
PYTHONPATH=src python -m adj_er_research.adj --adj-cli "$ADJ_LANG_CLI" \
  demo --model-dir /path/to/span-repair-model --limits 1 2 \
  --output run/span-repair-replay
```

On 168 independent synthetic notes with 229 annotated facts, learned routing
used 311 expert calls for both readers. Exact facts increased from 5 to 17.
False findings increased from 111 to 113. Exact native outcomes increased
from 87 to 90. The gain concentrated in complete sentences. Inline fragments
went from four to three exact matches out of 120. Forced routing and the
cache and proof comparisons are in
[the aggregate results](baseline/span_repair_results.json).

The field-constrained decoder was replayed against the archived model weights
on the same 168 notes with each resident limit. Learned and forced routing
retained their 311 and 672 calls, respectively. The decoder changed one
result in each mode, with one additional false finding and the same exact
finding and native result counts. Cache events matched at a fixed limit.
The archive remains the reference for the earlier span-repair measurements.
[Decoder regression](baseline/span_decoder_regression.json)

## Experimental reader selection

Two fixed-routing studies tested explicit start and end supervision and
learned citation admission. The boundary study used 302 calls on 192
synthetic DEV notes. At its best F1 point, the fused boundary policy
returned 48 exact findings and 169 false findings. The released profile
returned 26 exact and 110 false. That point exceeded the false-finding
budget in both layouts.

The admission study used 313 calls on a separate balanced 192-note
synthetic DEV cohort. The strongest budgeted natural-only model returned
31 exact findings, 72 false findings, and 105 exact native outcomes. The
released profile returned 26 exact, 70 false, and 102 exact native. The
best budgeted fit with synthetic augmentation returned 29 exact, 70 false,
and 103 exact native. Both caches reproduced the outcomes at limits one
and two. No tested point passed the full DEV gate. The aggregate report
records the operating points, oracle ceilings, and exact F1 counts.
[Reader selection results](baseline/reader_selection_results.json)
