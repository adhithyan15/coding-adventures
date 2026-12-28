# Medical paired bootstrap

Group already source-qualified evaluation records by joint meaning and original
source dependencies before reporting paired strict-joint F1 uncertainty. A mixed
note sharing source A and B stays with both single-note references. Case variants
and empty conservative meanings stay together. Row IDs never define independence.

```python
from medical_paired_bootstrap import groups, paired_f1

labels = groups((
    {"role": "old", "id": "a", "meaning": "fever", "dependencies": ("source-a",)},
    {"role": "old", "id": "case-a", "meaning": "fever", "dependencies": ()},
))
# A recorded in-memory draw transcript is enough to exercise the contract.
# This deterministic control is not a valid scientific random sampler.
result = paired_f1(((1, 0, 1),) * 2, ((2, 0, 0),) * 2,
                   labels, draw=lambda count, round_index: tuple(range(count)))
assert result["groups"] == 1
assert result["promotion_gate"] is False
```

Production consumers must explicitly bind a qualified sampling function
`draw(group_count, round_index)` returning an exact tuple of bounded indices.
The core acquires no host randomness, paths, clocks, environment, processes, SDKs
or default providers, and has no runtime dependencies. A source-sealed native
application owns its algorithm/seed, annotation ontology, completeness masks,
source provenance and one-shot evaluation. Shape validation does not prove that
a supplied sampler is uniform or independent. No capability generation is needed
for this pure-value core; provider effects require separate consumer declarations.

The result uses2000 paired cluster rounds and reports the observed candidate-
parent micro-F1 delta plus sorted percentile endpoints49/1949. Every repeated
cluster retains all its members' counts. Counts are integer TP/FP/FN0..4096;
each paired row preserves identical gold TP+FN before sampling;
empty frame populations score F1=1. Missing/invalid populations or provider draws
fail without fallback. Bounds are20000 records and two original source links per
record; they are input limits, not a runtime-isolation guarantee.

This is an independently reviewable part of the R1 router final-evaluation chain
(#23885/#23828), not a trained router or accepted expert release. Callers must
supply conservative empty-negative groups and preserve unknown annotations.
Intervals are diagnostics; their sign is not a model/clinical acceptance gate.
No source data, model weights, numerical dependencies or clinical validation are
included. Local R1 prospective seed38611 is an application pin, not an ambient
package default.

Run `PYTHONPATH=src python -S -m unittest discover -s tests -v` and `ruff check src tests`.
