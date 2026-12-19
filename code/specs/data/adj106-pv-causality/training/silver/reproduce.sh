#!/usr/bin/env bash
# ADJ106 phase 2c: the real-narrative silver tier (README section 12).  Run from training/.
#   usage: silver/reproduce.sh WORK EARLIER_EPMC_DIR BENCH_XML_CACHE MODEL_DIR LLM_PYTHON [FIRST_N]
# WORK                scratch directory (raw XML and model outputs; never inside the repository)
# EARLIER_EPMC_DIR    the phase-0a fetch (raw/epmc: index.json + XML), re-used, not re-downloaded
# BENCH_XML_CACHE     the benchmark's cached XML (read only for the PMCID / DOI / title / near-duplicate wall)
# MODEL_DIR           holds Qwen3-8B-Q4_K_M.gguf (sha256 pinned in build_silver.MODEL)
# LLM_PYTHON          a Python with llama-cpp-python 0.3.16
# FIRST_N             run the model on the first N planned documents of the seeded order (default: all)
set -euo pipefail
W=${1:?work dir}; OLD=${2:?earlier epmc dir}; BENCH=${3:?benchmark xml cache}; MODELS=${4:?model dir}; LPY=${5:?llm python}
FIRST=${6:-}
mkdir -p "$W/xml"
# 1. discovery + download (Europe PMC, rate-limited; benchmark PMCIDs are never fetched)
python3 -I silver/fetch_silver.py --out "$W/xml" --reuse "$OLD" --manifest ../benchmark/MANIFEST.json
# 2. gold answers (Naranjo tables), the benchmark wall, the seeded order
python3 -I silver/build_silver.py plan --xml-dir "$W/xml" --manifest ../benchmark/MANIFEST.json --bench-cache "$BENCH" \
    --out "$W/plan.json"
# 3. the local model points at evidence (cores 1-3; core 0 stays free for training)
taskset -c 1-3 nice -n 10 "$LPY" -I silver/qwen_quote.py --xml-dir "$W/xml" --plan "$W/plan.json" --model-dir "$MODELS" \
    --out "$W/runs.jsonl" ${FIRST:+--first "$FIRST"}
# 4. deterministic acceptance -> data/real_silver.jsonl.gz, data/real_silver_llm.jsonl, data/real_silver_stats.json
python3 -I silver/build_silver.py build --xml-dir "$W/xml" --plan "$W/plan.json" --runs "$W/runs.jsonl" --out data
# 5. silver precision on a seeded sample (README 12.7), then pin everything in the manifest and the card
python3 silver/precision.py --data data --n 150 --out data/real_silver_precision.json
python3 make_manifest.py
python3 make_card.py
# 6. fail-closed verification (labels re-derived from the pinned model output and from the source XML)
python3 verify_dataset.py data/*.jsonl.gz --silver-xml-dir "$W/xml" --allow-unchecked-real --allow-unchecked-phee
