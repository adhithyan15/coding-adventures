#!/usr/bin/env bash
# ADJ106 phase 3: local-LLM arms + the v2 extractor (v1 as reference) on the benchmark DEV split only (README 11).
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
# v1 reference row: v1's own code (git c18254ff7df) next to this checkout's training/ and rulebook/
R="$W/v1root"; mkdir -p "$R"
git archive c18254ff7df code/specs/data/adj106-pv-causality/extractor | tar -x -C "$R" --strip-components=4
ln -sfn "$PWD/../training" "$R/training"; ln -sfn "$PWD/../rulebook" "$R/rulebook"
taskset -c 1-3 nice -n 10 "$JAX_PY" v1_dev.py "$R/extractor" ../extractor/weights/v1/extractor_step4000.npz \
  ../extractor/results/v1/train_meta.json "$BENCH_XML" "$W/v1_dev.json"
taskset -c 1-3 nice -n 10 "$JAX_PY" score_dev.py --xml-dir "$BENCH_XML" --runs "$W"/runs_*.jsonl \
  --expect-prompts "$BUNDLE" --outdir results --scratch "$W/records" --v1 "$W/v1_dev.json"
"$JAX_PY" report.py results/phase3_dev.json results/phase3_dev.md --notes results/phase3_notes.md
"$LLAMA_PY" freeze.py phase4_freeze.json --dev-results results/phase3_dev.json
