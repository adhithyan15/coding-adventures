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
