#!/usr/bin/env bash
# ADJ106 phase 2: retrain the extractor and regenerate every result file.  CPU only.
#   usage: ./reproduce.sh WORKDIR
# Wall clock on a shared 4-core box: ~1.7 h per training run (two identical runs, one core each,
# are started in parallel for the replay comparison), ~15 min of evaluation afterwards.
# Needs jax 0.12.x, optax 0.2.x, numpy in the interpreter named by $PYTHON (default: python).
set -euo pipefail
W=${1:?workdir}
PY=${PYTHON:-python}
cd "$(dirname "$0")"
mkdir -p "$W/a" "$W/b" "$W/res/samples"
# 0. the training data must verify (no model, no network)
$PY ../training/verify_dataset.py ../training/data/*.jsonl.gz
# 1. two identical trainings (seed 0, 4500 steps, checkpoint every 500); same flags, separate processes
$PY train.py 0 4500 500 "$W/a/m" > "$W/a/log.txt" 2>&1 &
$PY train.py 0 4500 500 "$W/b/m" > "$W/b/log.txt" 2>&1 &
wait
# 2. replay of training: every checkpoint hash of run a must equal run b's
$PY repro_check.py compare "$W/a/m.meta.json" "$W/b/m.meta.json" "$W/res/repro_full.json"
# 3. checkpoint + threshold selection on the VALIDATION splits only
$PY evaluate.py select "$W/a/m" "$W/res/select.json"
SEL=$($PY -c "import json,sys;print(json.load(open(sys.argv[1]))['selected']['weights'])" "$W/res/select.json")
$PY -c "import json,sys;json.dump(json.load(open(sys.argv[1]))['selected']['thresholds'],open(sys.argv[2],'w'))" "$W/res/select.json" "$W/res/thresholds.json"
# 4. held-out test splits, per tier; narrative-only real text; replay of inference; timing
$PY evaluate.py test "$SEL" "$W/a/m.meta.json" "$W/res/select.json" "$W/res/test.json"
# 5. verifier negative controls (+ sample records), correction locality
$PY negative_controls.py "$SEL" "$W/res/select.json" "$W/a/m.meta.json" "$W/res/negative_controls.json" "$W/res/samples"
$PY corrections.py "$SEL" "$W/res/select.json" "$W/a/m.meta.json" "$W/res/corrections.json"
# 6. one record, verified standalone
for t in answered abstained real; do
  $PY verify_record.py "$W/res/samples/record_$t.json" --text "$W/res/samples/record_$t.txt" --weights "$SEL" \
      --thresholds "$W/res/thresholds.json" --expect-kind pointer-tagger --min-conf 0 --train-meta "$W/a/m.meta.json" \
      --expect-code-sha256 "$($PY -c 'import adj106_core as C;print(C.code_sha256())')" \
      --expect-rulebook-sha256 "$($PY -c 'import pipeline as P;print(P.rulebook_sha256())')"
done
# 7. what the deterministic flags buy (short runs, default XLA flags vs ours)
$PY repro_check.py short 0 150 "$W/res/repro_short.json"
# 8. the unit tests
$PY -m unittest test_extractor
