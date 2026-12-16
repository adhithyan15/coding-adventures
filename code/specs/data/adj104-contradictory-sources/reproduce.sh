#!/usr/bin/env bash
# ADJ104: retrain everything and regenerate every result file.  CPU only.
#   usage: ./reproduce.sh WORKDIR [PATH_TO_adj-lang-cli]
# Wall clock on a shared 4-core box: ~1.2 h of training (the four models in
# parallel, the generic LM is the longest) + ~1 h of evaluation.
set -euo pipefail
W=${1:?workdir}; CLI=${2:-}
PY=${PYTHON:-python}
cd "$(dirname "$0")"
mkdir -p "$W/final" "$W/res/samples"
# 0. ADJ103 must be importable: it lives next door (adj103-rulebook-inference/).
# 1. train (run these four in parallel if you have the cores)
$PY train104.py X  0 7000 "$W/final/X_s0"  64   # closed-output pointer extractor
$PY train104.py G  0 9000 "$W/final/G_s0"  64   # generic char LM, same structured output
$PY train104.py S1 0 5000 "$W/final/S1_s0" 32   # silent resolve, policy P1 (reliability)
$PY train104.py S2 0 5000 "$W/final/S2_s0" 32   # silent resolve, policy P2 (latest wins)
# 2. Q1 + Q3 evaluation, Q2 corrections, negative controls (+ sample records), cost
$PY evaluate104.py "$W/final" "$W/res/eval_s0.json"
$PY corrections104.py "$W/final" "$W/res/corrections_s0.json"
$PY negative_controls104.py "$W/final" "$W/res/negative_controls.json" "$W/res/samples"
$PY cost104.py "$W/final" "$W/res/cost_clean.json"
# 3. determinism: replay in two fresh processes; retrain bit-for-bit
$PY repro104.py replay "$W/final" "$W/res/repro_replay.json"
$PY repro104.py train X 0 300 "$W/res/repro_short.json"
$PY repro104.py train X 0 7000 "$W/res/repro_full.json" "$W/final/X_s0.meta.json"
# 4. the ADJ rulebook (needs a built adj-lang-cli: cargo build -p adj-lang-cli --release)
if [ -n "$CLI" ]; then $PY adj_arm.py "$CLI" "$W/res/adj_arm.json" "$W/final"; fi
# 5. one record, verified standalone
$PY verify104.py "$W/res/samples/record_resolved_by_precedence.json" \
    --doc "$W/res/samples/record_resolved_by_precedence.doc.txt" --weights "$W/final/X_s0.npz"
$PY summarize.py "$W/res"
