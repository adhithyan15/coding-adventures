#!/usr/bin/env bash
# ADJ106 phase 2c (README section 12): train v2+silver, replay, select on validation, test once, dev diagnostic once.
#   usage: ./reproduce_silver.sh WORKDIR [ARMS_DIR BENCH_XML_CACHE]
# The silver tier must already be built and pinned (training/silver/reproduce.sh).  One training run on one pinned
# core (~90 min) plus a 150-step replay; selection and tests take ~15 min.  ARMS_DIR is section 11's arms/ directory
# (its devset.py is the dev split guard) and BENCH_XML_CACHE the benchmark's cached XML; without them the dev
# diagnostic is skipped.  The benchmark test split is never read.  Needs jax 0.12.x, optax 0.2.x, numpy in $PYTHON.
set -euo pipefail
W=${1:?workdir}
ARMS=${2:-}
BENCH=${3:-}
PY=${PYTHON:-python}
cd "$(dirname "$0")"
mkdir -p "$W/a" "$W/replay" "$W/sel" "$W/res"
# 0. the training data must verify (labels re-derived from the pinned model output; XML optional here)
$PY ../training/verify_dataset.py ../training/data/*.jsonl.gz --allow-unchecked-real --allow-unchecked-phee \
    --allow-unchecked-silver
# 1. training: seed 0, 4500 steps, checkpoints every 500 and step 150, core 0 only
taskset -c 0 nice -n 10 $PY train_silver.py 0 4500 500 "$W/a/m" > "$W/a/log.txt" 2>&1
# 2. replay: a separate 150-step run of the same schedule must be bit-identical
taskset -c 0 nice -n 10 $PY train_silver.py 0 4500 500 "$W/replay/m" --stop-at 150 > "$W/replay/log.txt" 2>&1
$PY repro_check.py replay "$W/a/m.meta.json" "$W/replay/m.meta.json" "$W/res/repro_replay.json"
# 3. selection on the VALIDATION splits only (the step-150 replay checkpoint is not a candidate)
for f in "$W"/a/m.step*.npz; do
  b=$(basename "$f"); [ "$b" = m.step150.npz ] || ln -sfn "$f" "$W/sel/$b"
done
$PY evaluate_silver.py select "$W/sel/m" "$W/res/select.json"
SEL=$($PY -c "import json,sys;print(json.load(open(sys.argv[1]))['selected']['weights'])" "$W/res/select.json")
$PY -c "import json,sys;json.dump(json.load(open(sys.argv[1]))['selected']['thresholds'],open(sys.argv[2],'w'))" \
    "$W/res/select.json" "$W/res/thresholds.json"
# 4. test, once per arm: v2+silver on every tier; v2 on the silver slice (its other tiers: results/test.json)
$PY evaluate_silver.py test "$SEL" "$W/res/thresholds.json" "$W/res/test_v2_silver.json" v2_silver base,silver
$PY evaluate_silver.py test weights/extractor_v2_step4000.npz results/thresholds.json \
    "$W/res/test_v2_silver_slice.json" v2 silver
# 5. agreement with the precision sample (README 12.7)
P=../training/data/real_silver_precision.json
$PY evaluate_silver.py silver-precision weights/extractor_v2_step4000.npz results/thresholds.json \
    "$W/res/silver_agreement_v2.json" "$P"
$PY evaluate_silver.py silver-precision "$SEL" "$W/res/thresholds.json" "$W/res/silver_agreement_v2_silver.json" "$P"
# 6. the benchmark DEV diagnostic, once, through section 11's split guard (aggregates only)
if [ -n "$ARMS" ] && [ -n "$BENCH" ]; then
  $PY dev_diagnostic.py --arms-dir "$ARMS" --xml-dir "$BENCH" --out "$W/res/dev_diagnostic.json" \
      --arm v2=weights/extractor_v2_step4000.npz,results/thresholds.json --arm "v2_silver=$SEL,$W/res/thresholds.json"
fi
