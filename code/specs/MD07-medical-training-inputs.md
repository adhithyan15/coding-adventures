# MD07: hash-bound medical TRAIN inputs

## Purpose and boundaries

The PoE numerical application needs to bind every training payload to the exact
prospectively frozen corpus, rather than train on a path whose bytes were never
checked. This slice is a pure standard-library byte parser. It does not read
files, invoke numerical libraries, generate labels, start a worker, evaluate
DEV/TEST, select models or grant publication authority.

The caller supplies manifest bytes, an independently pinned SHA-256, and exactly
two payloads named `original-train.jsonl` and `train.jsonl`. The manifest may
describe heldouts; the parser never requests or accepts their payloads. Hashes
establish correspondence to the supplied pin, not authorship, medical truth or
the correctness of that caller's pin.

## Contract

- Accept only the `recursive_repair_corpus_v4` manifest with true prospective
  freeze flag. Require integer accepted/new/combined counts, positive and within
  two million total. The combined count must equal the sum.
- The manifest is at most1MiB, each payload at most256MiB and each JSONL row at
  most256KiB before decoding. Require exactly two payload names before creating
  a name set; count newlines before splitting into row objects. Reject non-UTF-8, duplicate
  JSON object keys, nonfinite JSON constants, malformed JSON and recursion errors.
  Reject overflowing numeric literals as well as NaN/Infinity constants. Require
  the exact supplied manifest digest and each payload's byte count/hash.
- Every nonempty JSONL row must be a TRAIN row with a unique bounded identifier,
  nonempty UTF-8 source no longer than the caller's context bound, and a list of
  at most 128 frames. No blank lines or missing trailing newline are permitted.
- Every frame must contain exactly the seven scalar attributes and two source
  offsets. Attributes are nonempty bounded strings. Offsets are actual integers,
  not booleans; they lie on UTF-8 character boundaries and frames may not overlap.
  The application still validates categorical schema, independently authored
  clinical labels, source semantics and split isolation before any experiment.
- Counts must match the frozen manifest for both populations and together.
  Reject any extra payload name, so heldout bytes cannot be accidentally passed
  to this training constructor. This is API separation, not OS confinement.
- Return an immutable byte-backed object with explicit manifest and two payload
  digests, counts and maximum source bytes. `records()` returns a fresh decoded
  copy: mutations cannot silently change a later training iterator or binding.

## Application qualification

The research application outside this package will use the resulting records
with the actual accepted expert's existing numerical encoder, JAX/AdamW update,
strict model/optimizer/RNG restore and the published training controller. A
short TRAIN-only fixture must demonstrate uninterrupted/resumed equality and
reject changed payloads, invalid source spans, changed model state and bad
optimizer counters. Fixed toy metric histories are not model-quality evidence;
the application's real DEV adapter must score actual decoder predictions.

The portable package cannot establish filesystem atomicity, launch/process
identity, host capability enforcement, clinical validity or final acceptance.
Those remain separately qualified application requirements. No numerical package
is added to repository CI; no dependency allowlist is changed.

## Acceptance

Site-free unit tests cover corruption, schema/UTF-8/overlap/count/split errors,
heldout payload rejection, immutable binding and valid replay. Line and branch
coverage must exceed 95%; Ruff and no-dependency build/import checks pass.
The actual 50,000-row cycle-4 TRAIN corpus is checked by the external application,
with exact manifest/payload identities retained. Full training remains blocked
until all original full application/finisher and resource criteria are met.
