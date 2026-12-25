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

