# Medical reader audit

Source-linked reporting for raw reader output and an identically grounded
pipeline. Retain gold labels absent from the model vocabulary rather than
dropping their denominators. Report exact spans, assertion/subject/time,
missing/extra joint frames, raw accepted confidence and configured-label gaps.

```python
from medical_reader_audit import audit_note
report = audit_note(
    row, logits, vocabulary, frozen_table, threshold=frozen_threshold,
    checked_record=record_checker, decode=original_decoder,
    validate=original_byte_validator, normalize=fixed_normalizer,
    score=original_joint_scorer, span_confidence=raw_confidence,
)
```

The caller binds unchanged source-checked services and paired original source/gold
populations. Counts are cross-checked against actual frame multisets. Grounding
can alter value/predicate or withhold a frame, but cannot introduce a span or
change quote, assertion state, subject or time. Events are bounded128sourcebytes;
seven vocab/eight logit heads are closed, finite, bounded and shape checked.

No model loading, host I/O, TEST access, checkpoint/threshold selection, calibration
or promotion occurs here. Callbacks are explicit manual narrow bridges, not
generated capability enforcement or truthful-provider/clinical adjudication.
Full callers separately pin service/source/runtime/data and all scientific,
one-shot, resource and deployment gates. Diagnostic errors are not auto-repaired.

Six site-free tests cover malformed bounds/outputs, false scores, changed grounded
state, source mismatch and missing model labels. Retained accepted-model numerical
compatibility controls are recorded in SOURCE_PROVENANCE.json. They establish no
new candidate improvement or complete finisher/clinical qualification.
