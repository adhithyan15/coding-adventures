# Shared per-note raw and identically grounded inference audit

This component consumes already-produced logits, original text and source-checked
reference frames. Explicit callbacks bind the unchanged decoder, byte validator,
literal normalizer, strict scorer and previously qualified confidence helper.
It performs no model loading, filesystem access, threshold search, TEST selection
or promotion. Numerical inference belongs to a separately source-bound caller.
The caller supplies the already-frozen threshold (U1 always0.0; PoE uses its
DEV-selected threshold). This component never fits or chooses that threshold.

For each note, retain the original raw and grounded completions, independently
checked strict joint counts, exact source spans and SHA256, raw accepted-span
confidence, withheld spans, boundary versus attribute errors, missing/extra frames
and gold labels absent from the model vocabulary. Never drop unrepresentable gold
or fabricate coverage for absent labels. Grounding can change value/predicate or
withhold a frame; it cannot add a span or change subject/time/assertion state.

Qualification uses malformed-source/logit/vocabulary/score/grounder controls and
bounded already-exposed accepted-model DEV parity. No candidate or fresh TEST
inference is allowed by this component. Confidence is a raw diagnostic, not
calibrated clinical certainty. Structural gold checks do not establish medical
truth. Full final population/one-shot/historical/resource/paging gates remain the
finisher's explicit responsibility; audit flags mean checked, not error-free.

## Portable publication

The publishable package exposes only audit_note and its explicit callbacks.
Source-checked caller references, original decoder/scorer/normalizer/confidence
services and same source/table population are mandatory. No native model loader,
filesystem, TEST selection or promotion service is selected by this core.
Narrow Python interfaces here are manual consumer bridges, not generated
capability enforcement or clinical correctness. The full caller pins every
service/source/runtime identity and all original scientific admission gates.
