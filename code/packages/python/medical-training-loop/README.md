# Medical reader training loop

The complete bounded update/checkpoint/DEV-selection controller for standalone
and Pool of Experts research. It executes every frozen batch, filters masked
slots, checks every loss, restores model/optimizer/RNG bytes and selects only
complete-coverage checkpoints under a frozen threshold grid and named gates.

```python
from medical_training_loop import Plan, Policy, run
from medical_training_loop.poe import GATES

plan = Plan(((0, 1), (2, -1), (1, 2)), unique_rows=3)
policy = Policy(2, (0.0, 0.3, 0.5, 0.7, 0.9), GATES)
# Bind already-verified source/data/parent/runtime SHA256 identities, one numerical
# Backend session and one exclusively-owned durable Journal at the application edge.
# outcome = run(plan, identities, policy, backend, journal)
```

`Backend.start/restore/update/capture/development` are narrow numerical session
operations. `Journal.latest/commit` handles already-scoped complete checkpoints.
The controller acquires neither service. A journal must atomically publish the
entire checkpoint, preserve earlier complete records, exclude concurrent writers
and propagate storage errors. The numerical adapter must independently validate
array schemas, optimizer counters, runtime versions, original data/source hashes
and application launch qualification. Hashes detect byte changes, not dishonest
providers, false labels or provenance authenticity. Importing this package does
not initialize native storage, randomness, a numerical runtime or a worker.

`poe_development` takes independently scored per-note DEV counts. It preserves
both earlier overall and positive-only F1 within one point, and separately gates
four earlier/fresh all/clinical-negative populations within one point. It rejects
missing populations and mismatched IDs/gold labels. It does not infer clinical
labels or calculate valid semantic/byte scores from raw predictions. Its ranking
matches the PoE development objective; final TEST/resource/paging gates remain
separate. A selected-development outcome grants no promotion authority.

## Validation

```sh
PYTHONPATH=src python3 -S -m unittest discover -s tests -v
```

Tests exercise complete control flow, crash/resume, corrupted payload/DEV history,
masked batches, missing gates, numerical/storage errors and the adversarial case
where aggregate F1 improves while positive extraction worsens. BUILD_windows uses
one cmd-compatible command. Runtime dependencies and OS capabilities are empty.

The small numeric fixture receipt records six actual accepted-expert JAX/AdamW
updates and exact uninterrupted/resumed model, optimizer and RNG equivalence in
the existing local numerical environment. The fixture's scored DEV notes are
controls, not model performance. A separate replay checks 256 already-exposed
parent DEV records against recorded raw counts; no new TEST predictions occur.
This optional local qualification installs nothing in CI and its machine-local
harness is not yet a portable application. Full disk/launch/corpus adapters and
the PoE final finisher remain follow-up work in #23828/#23823. These passing tests
are not full cycle4 qualification. The active frozen U1/BERT runs and champions
remain unchanged. See SOURCE_PROVENANCE.json for exact source identities.
