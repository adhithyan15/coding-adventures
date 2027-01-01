# Medical Pool routing contracts

Research component for [#23885](https://github.com/adhithyan15/coding-adventures/issues/23885).
An application supplies original UTF-8 source bytes, runtime windows and independently
annotated expert spans. `project` returns per-window labels: true for supplied gold,
false only for explicitly complete expert annotations, unknown otherwise. A numerical
trainer must mask unknown labels. A medication-negative note is not an observation-negative
note unless the caller explicitly supplies that separate completeness claim.

```python
from medical_pool_routing import Fact, Window, project, dispatch_metrics
source = b"patient current on warfarin"
experts = ("mycin", "medication_allergy")
targets = project(source, (Window(0, len(source)),),
                  (Fact("medication_allergy", 0, len(source), source.decode()),),
                  experts, ("medication_allergy",))
assert targets[0].labels == (None, True)
metrics = dispatch_metrics(targets, (("medication_allergy",),), experts)
assert metrics["medication_allergy"]["routed_gold_frames"] == 1
```

Each target carries its exact ordered expert registry; metrics reject reordered
or substituted registries. Metrics accept one note (at most 512 windows and 4,096
reference facts); applications aggregate the resulting per-note counts.

Blocked windows remain explicit, cannot become negatives and retain their gold in
overall dispatch coverage. `dispatch_metrics` reports eligible gold separately so a
context-limit miss is not mislabeled as a router miss. It never equates dispatch with
correct extraction. Completeness is a caller annotation claim, not clinical verification.
This pure component does not train a model, segment source, access a dataset, select a
threshold, page disk files or grant host capabilities. Native adapters, numerical
training, source/isolation audits, browser/resource checks and heldout model acceptance
remain separate qualification obligations. No new dependency, TEST access or public
model replacement is introduced. Controlled synthetic labels do not establish clinical
accuracy. See MED09 for bounds and failure semantics.

Run `PYTHONPATH=src python3 -S -m unittest discover -s tests -v`.
