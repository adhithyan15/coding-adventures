# Complete original-corpus coverage with targeted medical shorthand

This experimental extension preserves the published source-million baseline and
adds assistant-authored intended examples for its observed error categories.
It is not physician-adjudicated training data. The original million remains
unchanged; only the new targeted renderer filters implausible age/scope and
double-negation combinations. Concepts requesting a result are always queries.

From `code/specs/data/medical-shorthand`, generate a fresh private target root:

```sh
python -m source_curriculum.app /private/original-corpus /private/fresh-targets \
  --count 100000 --eval-count 2048 --seed 59377
python -m unittest source_curriculum.test_data
```

The generator indexes every original train/dev/test note and clause before
accepting targets. Shards are deterministic gzip with explicit byte/count/hash
budgets. Exact normalized cross-partition clauses and conflicting labels are
rejected. Semantic-case signatures and new target layout families are separated
before evaluation. Fresh development/test sets mix new target layouts and new
scenarios in the original grammar; shared language and prior test exposure
remain. The old test is exposed secondary regression data, never a selector.

Run the complete CPU schedule using the published run/cache and selected reader:

```sh
JAX_PLATFORMS=cpu OPENBLAS_NUM_THREADS=1 OMP_NUM_THREADS=4 \
  XLA_FLAGS='--xla_cpu_multi_thread_eigen=false intra_op_parallelism_threads=4' \
  python -m source_curriculum.train /private/original-corpus /private/targets \
  /private/original-run /private/published-reader /private/fresh-training \
  --allow-assistant-synthetic --checkpoint-every 5000 --seed 7259
```

Add `--resume /private/prior-training/step-000020000` and choose a fresh output
root to continue an exact optimizer checkpoint. Keep the original parent,
dataset, sampler settings, checkpoint cadence, runtime and numeric environment
unchanged. Best eligible model/threshold history survives resume, even when
the current optimizer checkpoint is worse. Cross-host bitwise equality has not
been established. The original signed cache can be regenerated from its exact
corpus and vocabulary and checked against the published run's cache hashes.

The training plan covers all 1,000,000 original and 100,000 targeted notes, then
100,000 balanced rehearsal draws: 37,500 updates at batch 32. Only checkpoints
after all original and targeted rows have been seen are eligible for deployment
selection. The published reader is the warm start; optimizer reset is explicit.
Safe numeric optimizer checkpoints and deterministic draw plans support exact
resume into a fresh root. Reproduction commands and measured results accompany
the completed run; no improvements are claimed before it finishes.

`render.py` and `schedule.py` are deterministic value transformations. `app.py`
and `train.py` are explicit host boundaries. See `required_capabilities.json`;
generated scoped interfaces and complete transitive/native analysis remain
gaps. Private paths and hashes are not OS confinement or source authentication.
Clinical rulebooks remain unconfirmed, LR scores uncalibrated and dosing
illustrative. No model downloads, hosted inference or private patient records
are needed for this experiment.


## Hybrid artifact publication

This is the code-only split of PR #22124. Historical corpus manifests and samples, selected numeric checkpoints,
predictions and captured case epochs are published in the Hugging Face dataset
`adhithyan15/medical-byte-reader-evidence` at immutable revision
`7acc4845ec37b6572f63a08d46add9c660e16250`, archive SHA256
`a83c14386aeba9fd744b654afe3eca1e3a9c07d1c5e2586882f1cce55a3855c7`.
Historical measurements and exact payloads also remain on the original PR branch.
The separate artifact-reference PR records the complete publication receipt.
Complete corpora and optimizer training kits remain separately preserved in
the original external standalone ZIPs; this archive is the historical Git
payload set and does not claim to include those complete kits.
Standard CI does not download research data or install numerical dependencies.
Use the explicit local qualification commands above in an already provisioned
research environment. Code tests generate bounded temporary fixtures instead
of treating missing historical data as a passing qualification.
