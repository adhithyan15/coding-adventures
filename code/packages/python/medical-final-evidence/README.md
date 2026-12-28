# Medical final evidence

One-shot immutable byte publication through one consumer-scoped attempt store.

```python
from medical_final_evidence import Journal
journal = Journal(attempt_store)  # explicitly attenuated to ONE attempt
journal.begin(serialized_identity_ticket)  # before heldout input access
journal.write("RESULT.json", serialized_result_bytes)
```

Conditional durable claim and atomic no-overwrite commit belong to the store.
The core checks exact bounded SHA256 receipts, chunks, closed names and state;
unknown outcomes permanently block it. No reset/retry/overwrite/default backend,
model selection or uploads exist. Bytes are opaque; model-specific JSON validity
belongs to the evaluator. Context exit must release handles and preserve failures.

The empty host profile describes core code only, never provider authority. Real
native/remote providers must declare and obtain their separate scoped/transitive
host grants. This manually authored Protocol is a generation gap, not generated
enforcement, sandbox, authenticity or proof of hostile-provider durability.
Memory/remote-like controls prove exercised contract behavior, not real cloud or
clinical validation. See MED10 and SOURCE_PROVENANCE.md. No models or heldouts
are included. Run `PYTHONPATH=src python3 -S -m unittest discover -s tests -v`.
