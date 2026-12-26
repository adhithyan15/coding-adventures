## E1: the label gate, and the setup of the local LLM arms (2026-12-25)

- Label gate (README 19.3, 19.17): a Claude worker judged the pre-registered 200 train
  labels. 184 clean, 13 partial, 3 wrong; lower Wilson bound 0.874; **passed**. The pass
  rests on a judging convention (a symptom given at an interval counts as its onset); read
  strictly, the gate would fail (19.17). The reviewer could see `NUMDAYS`. Counts and
  digests are in `results/2018/audit_round1.json`.
- B1/B2: the pinned Qwen3-8B and Phi-4-mini GGUFs were downloaded outside the
  repository and llama-cpp-python 0.3.16 was built CPU only (Metal turned off in a
  build copy of the sdist). Each model was smoke-loaded on a made-up sentence.
- Neither B1 nor B2 has been run on 2018, and no arm has been scored on 2018 test.
