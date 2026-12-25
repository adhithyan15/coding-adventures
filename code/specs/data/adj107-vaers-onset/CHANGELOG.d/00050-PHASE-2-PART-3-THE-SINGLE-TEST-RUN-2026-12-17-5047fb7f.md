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

