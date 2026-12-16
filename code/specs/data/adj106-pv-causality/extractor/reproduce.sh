#!/usr/bin/env bash
# ADJ106 extractor v2 (two label layers, README section 10): retrain and regenerate every result file.  CPU only.
#   usage: ./reproduce.sh WORKDIR [two-runs]
# One training run on one pinned core (~100 min on a shared 4-core box) plus a separate 150-step replay run of the
# same schedule; with "two-runs", a second full run in parallel instead (the box must have a second idle core).
# Then ~30 min of evaluation.  Needs jax 0.12.x, optax 0.2.x, numpy in $PYTHON (default: python), and git (for v1).
set -euo pipefail
W=${1:?workdir}
MODE=${2:-one-run}
PY=${PYTHON:-python}
cd "$(dirname "$0")"
HERE=$(pwd)
mkdir -p "$W/a" "$W/b" "$W/res/samples" "$W/replay"
# 0. the training data must verify (no model; raw sources optional here, required for the full check)
$PY ../training/verify_dataset.py ../training/data/*.jsonl.gz --allow-unchecked-real --allow-unchecked-phee
# 1. training: seed 0, 4500 steps, checkpoint every 500 (and step 150), one pinned core
taskset -c 0 nice -n 10 $PY train.py 0 4500 500 "$W/a/m" > "$W/a/log.txt" 2>&1 &
if [ "$MODE" = two-runs ]; then
  taskset -c 1 nice -n 10 $PY train.py 0 4500 500 "$W/b/m" > "$W/b/log.txt" 2>&1 &
fi
wait
# 2. replay of training
if [ "$MODE" = two-runs ]; then
  $PY repro_check.py compare "$W/a/m.meta.json" "$W/b/m.meta.json" "$W/res/repro_full.json"
fi
taskset -c 0 nice -n 10 $PY train.py 0 4500 500 "$W/replay/m" --stop-at 150 > "$W/replay/log.txt" 2>&1
$PY repro_check.py replay "$W/a/m.meta.json" "$W/replay/m.meta.json" "$W/res/repro_replay.json"
# 3. checkpoint + threshold selection on the VALIDATION splits only (the step-150 replay checkpoint is not a candidate)
mkdir -p "$W/a/replay150" && mv "$W/a/m.step150.npz" "$W/a/replay150/"
$PY evaluate.py select "$W/a/m" "$W/res/select.json"
SEL=$($PY -c "import json,sys;print(json.load(open(sys.argv[1]))['selected']['weights'])" "$W/res/select.json")
$PY -c "import json,sys;json.dump(json.load(open(sys.argv[1]))['selected']['thresholds'],open(sys.argv[2],'w'))" "$W/res/select.json" "$W/res/thresholds.json"
# 4. held-out test splits, per tier; narrative-only real text; replay of inference; timing
$PY evaluate.py test "$SEL" "$W/a/m.meta.json" "$W/res/select.json" "$W/res/test.json"
# 5. v1 on the same test documents (v1's code from git, v1's validation-selected thresholds), scored with v2's metrics
rm -rf "$W/v1" && mkdir -p "$W/v1/extractor"
git archive c18254ff7df -- . | tar -x -C "$W/v1/extractor"        # this directory as of v1 (code bc0c151a..)
ln -sfn "$HERE/../training" "$W/v1/training"
ln -sfn "$HERE/../rulebook" "$W/v1/rulebook"
$PY v1_baseline.py "$W/v1/extractor" "$W/v1/extractor/weights/extractor_step4000.npz" "$W/v1/extractor/results/select.json" "$W/v1_records.jsonl.gz"
$PY evaluate.py score "$W/v1_records.jsonl.gz" "$W/res/v1_scored.json"
# 6. verifier negative controls (+ sample records), correction locality
$PY negative_controls.py "$SEL" "$W/res/select.json" "$W/a/m.meta.json" "$W/res/negative_controls.json" "$W/res/samples"
$PY corrections.py "$SEL" "$W/res/select.json" "$W/a/m.meta.json" "$W/res/corrections.json"
# 7. one record each, verified standalone with every anchor (plain VERIFIED, exit 0)
for t in answered abstained real; do
  $PY verify_record.py "$W/res/samples/record_$t.json" --text "$W/res/samples/record_$t.txt" --weights "$SEL" \
      --thresholds "$W/res/thresholds.json" --expect-kind pointer-tagger --min-conf 0 --train-meta "$W/a/m.meta.json" \
      --expect-code-sha256 "$($PY -c 'import adj106_core as C;print(C.code_sha256())')" \
      --expect-rulebook-sha256 "$($PY -c 'import pipeline as P;print(P.rulebook_sha256())')" \
      --expect-weights-sha256 "$($PY -c 'import json,sys;print(json.load(open(sys.argv[1]))["selected"]["weights_sha256"])' "$W/res/select.json")"
done
# 8. tables
$PY summarize.py "$W/res" "$W/a/m.meta.json" > "$W/res/tables.md"
# 9. the unit tests
$PY -m unittest test_extractor
