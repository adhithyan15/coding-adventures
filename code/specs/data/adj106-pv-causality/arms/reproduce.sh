#!/usr/bin/env bash
# ADJ106 phase 3: local-LLM arms + v1 extractor on the benchmark DEV split only (README section 11).
#   usage: ./reproduce.sh WORKDIR [CASES]      CASES: all (default) | pilot | subset:N
# Needs:  LLAMA_PY  python with llama-cpp-python 0.3.16 (CPU build)
#         JAX_PY    python with jax 0.12.x, optax 0.2.x, numpy (the extractor's environment)
#         BENCH_XML directory of cached benchmark XML (<PMCID>.xml; hashes are re-checked)
#         MODELS    directory with the two pinned GGUF files (llm_arms.MODELS)
# Runs on cores 1-3 at nice 10 (core 0 is reserved for a training job). Resumable: re-run the same
# command after a kill. Nothing here reads, runs or scores a test-split case.
set -euo pipefail
W=${1:?workdir}
CASES=${2:-all}
: "${LLAMA_PY:?}" "${JAX_PY:?}" "${BENCH_XML:?}" "${MODELS:?}"
cd "$(dirname "$0")"
mkdir -p "$W"
BUNDLE=$("$LLAMA_PY" -c "import llm_arms as L; print(L.prompt_shas()['bundle'])")
for M in phi qwen; do
  taskset -c 1-3 nice -n 10 "$LLAMA_PY" run_arms.py --model "$M" --modes A,B --xml-dir "$BENCH_XML" \
    --model-dir "$MODELS" --out "$W/runs_$M.jsonl" --cases "$CASES" --expect-prompts "$BUNDLE"
done
taskset -c 1-3 nice -n 10 "$JAX_PY" score_dev.py --xml-dir "$BENCH_XML" --runs "$W"/runs_*.jsonl \
  --expect-prompts "$BUNDLE" --outdir results --scratch "$W/records"
"$JAX_PY" report.py results/phase3_dev.json results/phase3_dev.md
"$LLAMA_PY" freeze.py phase4_freeze.json --dev-results results/phase3_dev.json
