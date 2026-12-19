## Reading the numbers (hand-written; every figure is from the tables below)

**Bottom line: on the 52 dev cases no arm beats the majority baseline.** Always answering "probable" is right on
38/52 (73.1 %, Wilson 95 % CI 59.8-83.2). The best arm, Qwen3-8B answering directly (`qwen-A`), is right on 35/52
(67.3 %; 5.8 points below majority, paired bootstrap CI -15.4 to +3.9). It answers "probable" on 43 of its 50 answers.
Its confidence does not pick out the cases where it beats the baseline. On every prefix of its risk-coverage curve its
risk is equal to or higher than the majority baseline's risk on the same answered cases (section 7). It is a
probable-predictor with extra steps. It never answers "definite" (0/5) and finds 2 of the 9 "possible" cases.

* **Our extractors (`v2` primary, `v1` reference) answer 1 case of 52, and that answer is wrong.** v2 abstains on 51
  cases with `key_fact_not_reported`. It admits a `temporal_sequence` fact (Naranjo question 2) on only 4 of 52
  narratives and an `alternative_causes` fact on 9, and the rulebook (README 6.2) will not answer without both. This
  is the failure phase 2 predicted for narrative-only real text: the item classes were learned from mined template
  sentences and printed Naranjo tables, and the dev presentations state timing and alternative causes in clinical
  prose ("Two weeks after starting X ..."). v2 is marginally better than v1 on the post-hoc forced category
  (4 vs 3 right of 52) and the Naranjo total error (5.74 vs 5.85), both within noise. With abstention switched off,
  both extractors put most cases in "doubtful" (35 for v2), because unreported items score 0. **The verifier
  design did what it should: when evidence is missing it abstains instead of guessing. The extractor does not find
  the evidence.**
* **Mode B (LLM fills the ten questions with verbatim quotes; our gate and rulebook decide) answers 15-19 % of cases.**
  Its selective accuracy is no better than majority on the same cases: qwen-B 5/8 against majority 6/8, phi-B 3/10
  against 8/10. The quotes are the bottleneck. Only 64.8 % (Phi) and 78.9 % (Qwen) of emitted quotes are byte-exact
  in the text. The models normalise case, punctuation and Unicode, or splice words. Losing a mention quote makes the
  case `no_subject` (31 Phi, 20 Qwen cases); losing question 2 or 5 makes it `key_fact_not_reported`. The uniqueness
  rule is a minor factor: pinning ambiguous quotes to their first occurrence (`*-B-firstocc`, pre-registered) adds
  2-3 answered cases. Even with abstention switched off, the facts the LLMs extract give the right band in only
  27-33 % of cases, mostly "possible" where authors said "probable". The rulebook total
  is below the authors' total in 41 of 45 (Phi) and 42 of 46 (Qwen) cases, by 2.8-3.2 points on average (v2: below in
  45 of 46, by 5.7). Question 1 (literature) is almost never quotable from
  the narrative, and the authors also credit items (dechallenge detail, objective evidence) that the models mark
  `not_reported`, `dk` or `no`.
* **Phi-4-mini direct (`phi-A`) is clearly worse than majority:** 24/52 right, -26.9 points (CI -44.2 to -9.6). It
  spreads answers across all four bands. Its confidence is uninformative: risk stays near 50 % at every coverage.
* **Per category:** "definite" (n=5) is never answered correctly by any arm except once by phi-A. "possible" (n=9)
  recall is at most 5/9 (phi-A, which in exchange calls 11 of the 38 "probable" cases "possible"). With n=5 and n=9 every per-category
  interval spans most of [0, 1].
* **Untrusted output:** one Phi mode-B completion contained a raw newline inside a JSON string. llama.cpp's grammar
  for `maxLength` strings evidently admits control characters. The strict parser refused it and the case counted
  as `malformed_output`, an abstention, not a crash. No other completion failed to parse, and none hit the
  1200-token cap (maximum 608).
* **Cost (cores 1-3, nice 10, 3 threads, a shared box):** 5.2 hours of wall time for the four LLM arms on 52 cases.
  Phi: 29 s per document for mode A (which pays for evaluating the shared report) and 129 s for mode B. Qwen: 58 s
  and 140 s. Prompts average about 2,300-2,400 tokens, of which about 1,100-1,200 are evaluated per case after KV
  reuse. Mode B generates 370-420 tokens. The extractor costs 0.2-0.4 CPU seconds per document with 0.68 M
  parameters.
* **What 52 cases cannot tell us:** differences of a few cases between arms are not evidence. A Wilson interval on
  38/52 is about +-12 points. No arm's interval for the difference to majority excludes zero in its favour.

**Pilot and scope.** The first 5-case pilot, with each mode's long instructions in its own task file, ran Phi mode B
at 450 s per case (1.1 generated tokens/s, with the v2 training job and other sessions sharing the CPU). That
projected well beyond 10 hours, so scope cut (a) was applied: both modes' instructions were packed into the cached
system prompt, and `n_batch` went to 2048. The second pilot measured Phi at about 160 s and Qwen at about 210 s per
case, a projection of about 5.3 hours for all four arms. Cuts (b) and (c) were therefore not needed, and every arm
ran on all 52 dev cases. The full run took 5.2 hours. The first pilot's 1.5 cases were discarded unscored. The
prompts were frozen (`arms/prompts/FROZEN.json`, committed) before the full run.

**Replay.** `score_dev.py` recomputes every decision from the recorded raw outputs; two runs gave the same
decision-file sha256. Raw completions are not committed (they quote benchmark text). Their sha256, token counts and
timings are in `phase3_dev_raw.jsonl`, and the full lines stay in scratch.
