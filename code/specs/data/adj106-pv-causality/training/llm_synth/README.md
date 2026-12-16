# llm_synth -- locally rendered narrative tier (ADJ106)

Fact-first: `make_specs.py` samples the facts and the gold label (drug/event pairs and every literal are mined
from the phrase bank); a **local open-weights renderer** (Qwen3-8B Apache-2.0 or Phi-4-mini MIT, `llm.py`;
instructions in `prompt.md`) writes prose plus a verbatim quote per fact; `ingest.py` accepts a case only after
byte-level and independent checks (`ls_checks.py`). **No model has been run.** Claude-written prose is never
training text (repo owner's rule, 2026-12-16); see `../DATASET.md`.

    python3 make_specs.py --n 2000 --seed 106 --out specs.jsonl --batches batches      # batches/ is git-ignored
    ADJ106_MODELS=/models nice -n 19 python3 render_local.py --teacher A --batch batches/batch_00.jsonl --out out_00.jsonl
    python3 ingest.py --specs specs.jsonl --outputs out_*.jsonl --renderer-model "<Teacher.renderer_id>" \
        --out ../data/llm_synth.jsonl.gz --log ingest_log.jsonl
    (cd .. && python3 make_manifest.py)    # pins the new file's sha256 in data/manifest.json
    python3 ../verify_dataset.py ../data/llm_synth.jsonl.gz --allow-llm-synth --llm-specs specs.jsonl
    python3 -m pytest -q

`fixtures.py` builds renderer-shaped outputs by program from mined sentences; they are test doubles for
`test_llm_synth.py`, are registered only inside the test process and are in no tier.
