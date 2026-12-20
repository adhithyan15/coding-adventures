# Changelog

## Unreleased

- Replace dynamic registry loading with immutable teacher records read from a
  versioned JSON pin file, included in the software fingerprint. Preserve the
  original synthetic experiment's implementation tree for historical replay.

- Retain the completed rejected synthetic pilot and its raw evidence: one
  attempted case, wrong predicate and incomplete time coverage, zero gold or
  training exports. Add a clinical screening study protocol covering frontier
  comparisons, shared rulebook CAS reuse and correction-locality measurements.

- Version 2 separates question status from assertion polarity after live v1
  runs exposed that ambiguity. Questions have unknown polarity; ADJ returns a
  supported finding's polarity. Old records require the matching v1 code.
- Pin the application before long-running model work and refuse record creation
  if its code changes during inference, rather than pinning new files to work
  performed by an older already-loaded implementation.

- Add a local language-to-ADJ contract with byte anchors, explicit uncertainties,
  questions, denial, subject/time scope and review needs for uninterpreted text.
- Execute existing ADJ CPU reasoning, verification and explanation, recording
  private immutable bundles and exact model-free replay.
- Add the pinned GGUF teacher adapter with constrained decoding and recorded
  validation retries, distinct from the model-free test fixture.
- Start a resumable synthetic-candidate pipeline with scenario-family splits
  and human-reviewed training export into hashed JSONL shards.
- Add native integration tests, negative controls and Linux offline checks.
