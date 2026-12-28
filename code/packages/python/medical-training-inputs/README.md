# Medical training inputs

A pure standard-library gate between frozen PoE corpus bytes and a numerical
training application. It verifies a pinned manifest, both exact TRAIN payloads,
all row counts/identities and every UTF-8 evidence boundary before encoding.
It accepts no heldout payload, file path, native provider or implicit service.
Manifest/payload/line byte budgets and pre-split newline counts bound parsing;
overflowing numeric literals and nonfinite constants fail closed.

```python
from medical_training_inputs import bind_training

bound = bind_training(manifest_bytes, independently_pinned_sha256, {
    "original-train.jsonl": accepted_train_bytes,
    "train.jsonl": repair_train_bytes,
}, context=128)
rows = bound.records()  # Fresh objects; mutations cannot change bound bytes.
```

The calling application supplies already-read bytes and an independent pin.
The empty capability declaration is truthful for this pure parser only: it
does not cover a caller's filesystem, numerical runtime, launcher or publisher.
It is not a sandbox and hashes do not authenticate their own expected values.

This is structural input admission, not proof of medical correctness, label
authoring independence, train/heldout isolation, accepted categorical schema,
training success, final acceptance or clinical safety. The application must
check those independently. No model, generated corpus or numerical dependency
is bundled. The prospective cycle-4 manifest and its historical parent remain
immutable research inputs; this package does not rewrite them.

Run `PYTHONPATH=src python3 -S -m unittest discover -s tests -v`. See
[MD07](../../../specs/MD07-medical-training-inputs.md) for the contract and the
[canonical research queue](https://github.com/adhithyan15/coding-adventures/issues/23828)
for remaining full application/finisher qualification.
