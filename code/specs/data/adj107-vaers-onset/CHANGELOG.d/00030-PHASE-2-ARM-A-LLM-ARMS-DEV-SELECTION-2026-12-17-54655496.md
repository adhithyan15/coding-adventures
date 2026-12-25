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

