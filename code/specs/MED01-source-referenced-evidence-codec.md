# MED01: source-referenced byte-reader evidence codec

## Purpose

Preserve a complete canonical paired extraction audit while storing source spans,
labels and exact confidence values instead of repeated derived JSON. This is a
storage contract, not a new model, clinical assessment, capacity grant or native
publisher. Original source resources must remain available: artifacts are explicitly
not self-contained.

## Explicit ports and wire

`Codec` receives an ordered manifest of raw-row and annotation/window hashes, two
named expert vocabularies, ordinal lookup, narrowly scoped source lookup, and a
CPU replay callback. There is no disk, network, SDK, clock, environment, process,
model-loader, inference or backend default. The consumer binds actual source,
vocabulary, table, replay and runtime provenance; matching digests alone cannot
authenticate those capabilities. Python protocols document these narrow ports.

Before source acquisition, close ordinal type/range and its expected raw-row hash.
After acquisition, verify raw-row bytes and complete annotation/window identity.
Missing, changed, reordered or sibling resources fail without fallback.

A bounded canonical paired JSONL record is reduced to a versioned binary frame:
source/epoch/wire hashes, source ordinal, per-arm route selection/probabilities,
cache counters, every accepted unfiltered neural span and all seven attributes,
and every withheld span/reason/confidence. Attribute indices use an exact mixed
radix. Confidence preserves float64 bits and integer0/1 distinction. Accepted and
withheld intervals must be disjoint original UTF-8 spans. Decode checks both
endpoints and the joint accepted/withheld union in BOTH arms before any replay
callback, including malformed records with self-consistent wire headers. Both arms are stored
independently, with no duplicated-inference equality assumption.

Decoding invokes the explicit CPU replay callback, not a neural model. Encoding
must decode its result and compare the ENTIRE original canonical wire before
returning any stored bytes. Unexpected diagnostic fields, changed CPU derivations,
trailing bytes, invalid labels/masks, malformed bounds and nonfinite confidence
fail closed. No original diagnostic is silently discarded because a score agrees.
The consumer's original wire digest and stored-frame digest remain separate.

## Generic limits and limits of assurance

The package supports two explicitly named experts,1–20000 ordered source pins,
seven fixed extraction attributes, up to512source windows/context128bytes,
8MiB canonical original records, and128KiB encoded frames. Limits are prospectively
chosen format boundaries, not evidence that every application fits. Five decoder
withholding reasons are the format's closed vocabulary; applications with other
semantics require a new version, not silent remapping.

The package's integrity checks are not OS confinement, immutable-storage proof,
codec provenance, CPU-runtime attestation or clinical validation. Source services
may access only consumer-authorized resources. CPU replay must be independently
qualified and deterministic. This slice does not publish application replay code,
production source manifests, model weights, datasets or native authority.

## Verification

Use site-free stdlib tests,95%+ line/branch coverage, typed wheel/sdist/import,
Ruff, repository dependency and scoped monkey-policy checks, and actual Go BUILD
front validation. Cover exact UTF-8 and confidence roundtrips, disjoint intervals,
all withholding reasons, wrong ordinal/source/annotation hashes before replay,
malformed/truncated/trailing frames, changed derivations, closed vocabularies,
constructor validation, alternate in-memory grants and fail-closed ports.

Separate private engineering parity checks compare this public source epoch with
its predecessor through the same captured CPU replay service. Such controls are
not blanket qualification of a running model/application or acceptance result.
