# Medical router source checker

A dependency-free research component for #23885. Supply UTF-8 bytes and an explicit
immutable catalog; recover expert references and source byte intervals under a
controlled authoring grammar. Object stores, byte streams and filesystem adapters
can all supply bytes: no native backend, path, SDK or host authority is acquired.

```python
from medical_router_corpus import Concept, recover
entries = (Concept('mycin', 'mycin_observation', 'obs_fever_present', ('fever',)),)
r = recover(b'patient now: reports fever.', entries)
assert r.items[0].expert == 'mycin'
assert r.items[0].quote == 'patient now: reports fever.'
```

Finished-source parsing is independent of generator intentions and model predictions.
The three named surface families support patient/family, time, query/denial/uncertainty,
non-ASCII prefixes and repeated quotes. An explicit nonasserted metadata form records
its quoted concept pair separately and emits no clinical reference. Ambiguous aliases,
unsupported syntax, unknown concepts and source over128bytes fail closed. Alias tables
and seven-attribute meanings are supplied or computed explicitly, never inferred by a
model. A negative is meaningful only within this complete controlled authoring contract;
it does not turn missing real-world annotations into complete reference labels.

This is not a general clinical parser, medical truth oracle or data licence/consent
check. Source checking alone does not establish split isolation, corpus diversity,
model accuracy, disk paging or training readiness. The application must qualify every
payload and historical exclusion, preserve partial annotations elsewhere, and retain
all finite-vocabulary/unreviewed-synthetic limitations. No numerical CI dependencies,
TEST evaluation, promotion or public model replacement are introduced.
