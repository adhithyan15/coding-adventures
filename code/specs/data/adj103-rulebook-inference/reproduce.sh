#!/usr/bin/env bash
# ADJ103: retrain everything and regenerate every result file.  CPU only.
#   usage: ./reproduce.sh WORKDIR [PATH_TO_adj-lang-cli]
# Wall clock on a shared 4-core box: ~1.5 h (training dominates).
set -euo pipefail
W=${1:?workdir}; CLI=${2:-}
PY=${PYTHON:-python}
cd "$(dirname "$0")"
mkdir -p "$W/final" "$W/res"
# 1. train (run these four in parallel if you have the cores)
$PY train.py cls  0 10000 "$W/final/stage1_s0" 128   # stage 1: (query, sentence) -> relevant?
$PY train.py ptr  0 3500  "$W/final/stage2_s0"       # stage 2: evidence + query -> copy parent / none
$PY train.py eptr 0 5000  "$W/final/Eptr_s0"         # baseline E: end-to-end pointer model
$PY train.py lm   0 8000  "$W/final/E_s0"            # baseline E: plain LM (attention readout)
# 2. evaluate, correction locality, verifier negative controls (+ sample records)
$PY evaluate.py          "$W/final" 0 "$W/res/eval_s0.json"
$PY corrections.py       "$W/final" 0 "$W/res/corrections_s0.json"
$PY negative_controls.py "$W/final" 0 "$W/res/negative_controls.json" "$W/res/samples"
# 3. replay: does retraining from the record reproduce the weights bit-for-bit?
$PY repro_check.py cls 0 300 "$W/res/repro_short.json"
$PY repro_check.py ptr 0 3500 "$W/res/repro_full.json" "$W/final/stage2_s0.meta.json"
# 4. arm R (needs a built adj-lang-cli: cargo build -p adj-lang-cli --release)
if [ -n "$CLI" ]; then $PY arm_r.py "$CLI" "$W/res/arm_r.json"; fi
# 5. one record, verified standalone
$PY verify_record.py "$W/res/samples/record_0.json" --doc "$W/res/samples/record_0.doc.txt" \
    --stage1 "$W/final/stage1_s0.npz" --stage2 "$W/final/stage2_s0.npz"
$PY summarize.py "$W/res"
