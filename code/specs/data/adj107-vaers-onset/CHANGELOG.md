# Changelog -- ADJ107 VAERS onset evidence

## phase 3: LLM confidence on the extended test sample (2026-12-17, in progress)

* README 18 pre-registers the extended run:
  * the 400 plus every answerable test row (948);
  * confidence from raw per-token log-probs, with risk-coverage curves, AURC and coverage
    at 5/10/20% wrong;
  * replay identity against the 17.1 run;
  * compute and peak RSS.
* `arms/llm_arm.py`: `--which test-ext` and `--steps`, plus `StepRecorder`, a logits
  processor that returns the logits unchanged.
* **Fix: the first `StepRecorder` kept every step's logits.** The process grew about
  40 MB per row, and the 16 GB container ran out of memory every 20-60 rows. It now holds
  one step's logits at a time. On three re-run rows, log-probs were byte-identical to the
  first version's. See README 18.5 and `lessons.d/a-per-step-logits-recorder-...md`.

## phase 2, part 3: the single test run (2026-12-17)

* Our frozen arms on test (README 17, `results/2019/test_arms.json`):
  * A+ phrase-answerable rows: 1.63% abstain and 1.29% wrong, so **the owner's bar is met
    on test**;
  * A+ date-answerable rows: 16.5% / 4.4%, which fails the bar;
  * arm A: 11.9% coverage, 2.6% adjudicated wrong.
* The LLM arms on the test 400 (README 17.1, `results/2019/test_llm.json`):
  * Qwen3-8B: 41.1% raw wrong, adjudicated 34.5%. On answerable rows it abstains on 0%
    and is wrong on 5.7%, so it fails the bar.
  * Phi-4-mini: 45.7% raw wrong, adjudicated 37.0%. It abstains on 77% of
    phrase-answerable rows.
* Adjudication on test: `adjudication/test_{A,Aplus,qwen,phi}.json`. They hold counts
  only, and the verdicts stay private.

## phase 2, part 2: the owner's bar, v2, LLM dev results, the freeze (2026-12-17)

* LLM arms on the dev 400 (README 13.3):
  * Qwen3-8B: 37.5% raw wrong, adjudicated 32.3%;
  * Phi-4-mini: 43.5% raw wrong, adjudicated 37.0%.
  * On rows that state the answer, Qwen abstains 1.7% but is wrong 12.1%; Phi abstains
    61%.
* v2 masked-negative training (14). Under the 14.2 rule v1 stays as the 12.3 arm A.
* Arm A+ (15, 16): grammar-proposed, model-scored candidates (`evaluate.py cands`), the
  date reader D (`extractor/dates.py`) and the combined arm (`evaluate.py plus`).
  * **Round 1:** phrase-answerable abstention 1.98% (bar met), wrong 2.02%; date rows
    fail.
  * **Round 2** (pre-registered in 16.3 before it ran):
    * D v2, developed on train only;
    * a clash between A-cand and D abstains;
    * selection meets both halves of the bar when it can.
  * **Round 2 dev result** (v1:1000, tau 0.05):
    * phrase-answerable rows: 1.98% abstain, 1.62% wrong, so **both halves of the bar
      are met**;
    * date-answerable rows: 14.3% / 2.6%;
    * all labelled rows: P-all wrong 24.5% raw, 19.6% adjudicated.
* `evaluate.py frozen` (6.5, 16.6): applies the frozen arms unchanged to one split. On dev
  it reproduces every dev number and the A+ decisions byte for byte.
* `--split` on `tag`, `cands`, `llm_report` and `adjudicate`. The test adjudication draw
  has its own seed; the dev draws are unchanged.
* `adjudicate.py` accepts arm `A+`.
* Tests: extractor 47, arms 40, builder 80. Branch coverage 94-99% of the new modules.
* README 13.3, 16 (round 1, the dev look, round 2, results, the freeze).

## phase 2: arm A, LLM arms, dev selection (2026-12-17)

* `extractor/`: `adj107_core.py` (ADJ106 extractor-v2 encoder with one BIO head, pools,
  batch mix, trainer with code, batch and weight digests, Viterbi tagger, resolver),
  `train.py`, and `evaluate.py` (dev tagging per checkpoint; 12.3 grid and selection; A,
  A0 and M on full dev and the shared 400; span metrics, strata, replay digest).
  17 tests.
* `arms/`:
  * `llm_arm.py`: pinned GGUFs, segment-safe prompts, greedy decoding under the schema
    grammar, prompt-bundle pin, resumable runs.
  * `score.py`: 2,000-byte cut, seeded dev sample and pilot, strict parser, grammar
    benefit, Wilson tally.
  * `llm_report.py` and `adjudicate.py` (6.7).
  * Frozen prompts.
  * 38 tests, 95% branch coverage.
* Results (dev):
  * Arm A selected at step 2,000, tau 0.9: 423 right / 16 wrong / 3,494 abstain (3.6%
    wrong on answered, coverage 11.2%). A0 on the same cut: 18.3% at 17.0%.
  * Adjudicated: A, 2 real misreadings in 439 answers; A0, 10.6%.
* Security review round 2 follow-ups:
  * private outputs refuse symlinks and repo paths, and are created 0600;
  * CSV fields are capped at 64 KiB;
  * the grammar's digit conversion is capped (the rebuild is byte-identical).
* README: status, 13 (results and phase-2 divergences).

## phase 1: builder, labels, audit (2026-12-17)

* `feasibility/`: the two section-3 scripts, byte-identical to their pinned digests; they
  reproduce `results/2019/feasibility.json` and `interval_agreement.txt` exactly.
* `builder/onset.py`: interval grammar G2 (`[lo, hi]` days; less-than, ranges, decimal
  guard), context filter v2, `NUMDAYS` validation, `onset_interval` labels, arm A0, date
  labels. `builder/groups.py`: identical + MinHash/LSH near-duplicate grouping, versions of
  one report grouped, salted split. `builder/build.py`: digest- and size-checked zip reader;
  writes local records and committed counts; never scores test. `builder/audit.py`:
  stratified sampler (seed committed first), A0-error sampler, Wilson tally.
  `builder/test_builder.py`: 70 tests, 98% branch coverage of the builder.
* Results (2019): 5,296 labels (train 4,235 / dev 506 / test 555); 47,303 groups. Audit
  round 1 (filter v1) failed the gate (0.822); round 2 (v2) passed (0.886); round 3 (G2's
  changed labels) passed (0.902). A0 on dev: 545 right / 121 wrong / 3,267 abstain.
  A0-error diagnostic: 24% of sampled A0 wrongs are oracle disagreements.
* README: status, 3.6-3.7, 4.5-4.7, 5.4, 6.2b, 6.7 (adjudicated wrongs, pre-registered
  before any arm ran), 9, 11 (divergences, including that A0 test counts were printed
  twice by the builder and not used).

## phase 0: spec (2026-12-17)

* README.md: question; data source, terms and manual acquisition (the site's CDN refuses
  automated requests; no workaround); MedDRA caveat; privacy and commit policy (no
  narrative text, IDs or per-report labels committed); 2019 feasibility counts (provisional,
  script digests pinned); `onset_interval` labels verified against `NUMDAYS` with an
  onset-context filter from a 30-label audit; pre-registered 200-label precision gate;
  grouped, salted split; arms (extractor, rule baseline, Qwen3-8B, Phi-4-mini, majority);
  LLM cost budget; metrics, success criteria and freeze; phases.
