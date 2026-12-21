# Local language interpretation plus executable medical knowledge

This working prototype separates a small learned reader from editable CPU
normalization, clinical rule assets and deterministic ADJ execution:

```mermaid
flowchart TD
  A[Original UTF-8 medical shorthand] --> B[228k-parameter byte reader]
  B --> C[Saved spans and inferred state / subject / time]
  C --> D[CPU grounding against a versioned alias asset]
  D --> E[Typed ADJ facts / uncertainty / questions]
  R[Versioned candidate rulebooks in CAS] --> F[Native CPU reasoning]
  E --> F
  F --> G[Review flags / clarification / source gaps / proofs]
  G --> H[Immutable records and exact reasoning replay]
```

The assistant generated intended interpretations and 100,000 distinct training
notes; actual local CPU training produced 228,152 parameters in a 921,704-byte
weights file. Training continuation peaked near 2.5 GB RAM. A measured warm
reader+decoder+normalizer benchmark on Linux has median 13.0 ms and p95 16.1 ms
over sixty evaluations of six short notes, with roughly 35 MB process peak RSS.
It excludes model loading and native reasoning; Mac behavior is unmeasured.

`adult; on MTX qwk; Bactrim?` now reaches an actual CPU hypothetical interaction
review flag with source-byte proofs. Six fixed development checks distinguish
current, denied, family, historical and uncertain use. Uncertainty leads to a
clarification requirement. These are not independent clinical accuracy results.

The selected demonstration checkpoint achieves 79.58% strict frame/span F1 and
59.38% whole-note accuracy on 512 new synthetic notes from four additional
realization families. Known vocabulary and phrase components are shared. Raw
neural scores, all earlier failures, the alternative dev-F1 winner and later
development-control-based model selection remain explicit. There is no claim
of frontier parity, independent clinical validity or arbitrary medical coverage.

The CPU alias asset can correct entity normalization without changing weights;
the rulebook can change conclusions without rerunning language interpretation.
Both require clinical/terminology verification before deployment. Raw neural
outputs remain available to distinguish an interpretation error from an alias
or rule error. General goal-directed follow-up planning is still future work.

The immediate contribution is an executable, inspectable research artifact and
a synthetic-training baseline. The next accuracy study needs broader language
coverage, independently assessed text, reviewed rule applicability and a frozen
strong-model comparison. Physician labeling was not needed to start training.
See [HANDOFF.md](HANDOFF.md) for exact results, controls, limitations and commands.
