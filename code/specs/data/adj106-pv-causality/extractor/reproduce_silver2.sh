#!/usr/bin/env bash
# ADJ106 phase 2d (README section 13): three warm-start fine-tunes of v2, selection on VALIDATION only, the stop rule.
#   usage: ./reproduce_silver2.sh WORKDIR [BENCH_XML_CACHE]
# Three 1,500-step runs on one pinned core (~32 min each), validation selection (~5 min on 4 cores), a 150-step replay.
# Only if select_2d.py says "positive" does the script score the held-out test splits (once, selected config only) and,
# with BENCH_XML_CACHE, run the benchmark DEV diagnostic once (dev_diagnostic.py; default --arms-dir, its split guard is
# sha-pinned).  The benchmark test split is never read.  Needs jax 0.12.x, optax 0.2.x, numpy in $PYTHON.
set -euo pipefail
W=${1:?workdir}
BENCH=${2:-}
PY=${PYTHON:-python}
cd "$(dirname "$0")"
# 1. training: C1, C2, C3 (README 13.2), seed 0, core 0 only; all three before any validation number is computed
for c in C1 C2 C3; do
  mkdir -p "$W/$c"
  taskset -c 0 nice -n 10 $PY train_silver2.py train $c "$W/$c/m" > "$W/$c/log.txt" 2>&1
done
# 2. selection on the VALIDATION splits only: v2 reference + every candidate checkpoint (step 150 is replay-only)
mkdir -p "$W/sel/v2" "$W/res"
ln -sfn "$PWD/weights/extractor_v2_step4000.npz" "$W/sel/v2/m.step4000.npz"
for c in C1 C2 C3; do
  mkdir -p "$W/sel/$c"
  for f in "$W/$c"/m.step*.npz; do b=$(basename "$f"); [ "$b" = m.step150.npz ] || ln -sfn "$f" "$W/sel/$c/$b"; done
done
for a in v2 C1 C2 C3; do $PY evaluate_silver.py select "$W/sel/$a/m" "$W/res/select_$a.json"; done
$PY select_2d.py "$W/res/select_v2.json" "$W/res/select_2d.json" \
    C1="$W/res/select_C1.json" C2="$W/res/select_C2.json" C3="$W/res/select_C3.json"
# J KEY[.KEY]: one field of select_2d.json (a dotted path, no code evaluated)
J() { $PY -c "import json,sys;d=json.load(open(sys.argv[1]))
for k in sys.argv[2].split('.'): d=d[k]
print(d)" "$W/res/select_2d.json" "$1"; }
# 3. replay of the configuration the rule names (README 13.6)
RC=$(J replay_config)
mkdir -p "$W/replay_$RC"
taskset -c 0 nice -n 10 $PY train_silver2.py train "$RC" "$W/replay_$RC/m" --stop-at 150 > "$W/replay_$RC/log.txt" 2>&1
$PY train_silver2.py replay-check "$W/$RC/m.meta.json" "$W/replay_$RC/m.meta.json" "$W/res/repro_replay.json"
# 4. the stop rule (README 13.4): a negative verdict ends the phase here
if [ "$(J verdict)" != positive ]; then echo "phase 2d: negative; no test, no dev diagnostic"; exit 0; fi
SC=$(J selected.config); SS=$(J selected.step)
SEL="$W/$SC/m.step$SS.npz"
$PY -c "import json,sys;json.dump(json.load(open(sys.argv[1]))['selected']['thresholds'],open(sys.argv[2],'w'))" \
    "$W/res/select_2d.json" "$W/res/thresholds.json"
# 5. test once, selected configuration only (v2's test numbers: results/test.json, results/silver/test_v2_silver_slice.json)
$PY evaluate_silver.py test "$SEL" "$W/res/thresholds.json" "$W/res/test_$SC.json" "$SC" base,silver
$PY evaluate_silver.py silver-precision "$SEL" "$W/res/thresholds.json" "$W/res/silver_agreement_$SC.json" \
    ../training/data/real_silver_precision.json
# 6. benchmark DEV diagnostic, once (aggregates only)
if [ -n "$BENCH" ]; then
  $PY dev_diagnostic.py --xml-dir "$BENCH" --out "$W/res/dev_diagnostic.json" \
      --arm v2=weights/extractor_v2_step4000.npz,results/thresholds.json --arm "$SC=$SEL,$W/res/thresholds.json"
fi
