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

