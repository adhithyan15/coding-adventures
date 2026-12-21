# Changelog

## Unreleased

- Add optional explicit CPU literal-alias grounding, separately content-addressed
  from weights/rules, retaining raw completions, exact matched-byte evidence and
  every changed/withheld identity. Preserve neural scope/state/spans, withhold
  unknown/ambiguous entities, and replay grounding without model inference.
- Keep raw neural and hybrid scores separate; freeze a prospective four-family
  synthetic set after observing the earlier raw test and before implementing
  the normalizer. Publish all results without clinical-accuracy claims.

- Refine training-only plain shorthand after recorded development failures;
  retain byte-identical dev/test files, earlier checkpoints and all diagnostics.
  Add validated local checkpoint continuation with parent hashes and a fresh
  optimizer, separate from exact interrupted-run resume.

- Add explicitly authorized assistant-authored structured-state-first medical
  supervision with exact byte spans and disjoint realization families.
- Materialize bounded distinct JSONL corpora and validate provenance, hashes,
  deterministic regeneration, labels, split isolation and text collisions.
- Train the unchanged factorized byte reader with actual CPU gradient updates,
  immutable checkpoints, dev selection and complete held-out predictions.
- Reuse CAS deployment and native ADJ execution/replay on actual predictions;
  retain failures without substituting reference interpretations.
- Preserve historical source restrictions, clinical-review gates, earlier
  negative reader results and the separate richer untrained candidate bank.
