# Sensor-gap checkpoint artifact v1

## Purpose and boundary

This specification defines a small data-only checkpoint bundle for one
`sensor-gap-comparison` run. The artifact package owns canonical encoding,
bounded validation, digest checks, and replay through injected projection,
transform, and model-restore collaborators. It receives an already completed
in-memory result and must not refit a model or open files, use a clock, access
the network, or consult the environment. The sibling `sensor-gap-bench`
command binds those operations at its application edge.

Export the validation-preferred eligible `tanh4` arm with seed 7 as a research
specimen, including when that specimen loses. If no eligible `tanh4` arm
exists, return benchmark-only status and no specimen. Keep specimen results
distinct from family means and from the strongest simple baseline. The export
does not claim that the specimen is the overall winner.

The bundle is a reproducible, bounded data description. It contains no
executable payload and no raw real rows. It is not uploaded or published by
this feature, and it makes no assumption that model weights may be
redistributed. Public-source, installed-command, and wheel bindings are
separate consumer work; the pure artifact contract can be exercised using
owned synthetic fixtures without a public dataset.

## Canonical bundle

Encode one UTF-8 JSON object with sorted keys, compact separators, and finite
standard JSON numbers. Its exact canonical bytes are the bytes hashed by
SHA-256. Reject any encoding whose complete byte length exceeds 32 KiB; the
limit includes all JSON syntax. Re-exporting the same input must produce
identical bytes and digest.

The versioned schema binds, at minimum:

* artifact schema version and comparison/source/preprocessing identities;
* source and wheel SHA-256 identities where available;
* UCI member name, archive/source provenance, and source attribution;
* chronological split and mask identity, generator identity for generated
  data, and the exact ordered feature names and units;
* frozen scaler means and scales, residual target/anchor definition, selected
  arm identity, model widths and activations, and seed 7;
* checkpoint records at steps 0, 128, and 256, each with its canonical
  checkpoint digest and bounded data-only parameters;
* evaluation identity and one owned masked example sufficient to replay the
  specimen without carrying raw real rows.

For the UCI attribution, preserve Candanedo (2017), DOI `10.24432/C5VC8G`, the
source and CC BY 4.0 links, the modifications made for this use, timezone
`UNKNOWN`, and the indoor exclusions. Attribution describes the input
provenance; it is not a grant of model-weight redistribution rights. Do not
include raw UCI records or an executable field in the schema.

Each artifact component has an exact field set and fixed types. Canonical
feature order, units, arm, seed, topology, activation, and checkpoint steps
are protocol constants, not caller-selectable extensions. The digest supplied
independently by the consumer is the expected digest; recomputing a digest
from received bytes is necessary but is not a substitute for comparing it to
that expected value.

## Tanh4 checkpoint triplet v1

The pure checkpoint validator accepts the `checkpoints` array from already
accepted artifact wire data and a separate ordered tuple of three expected
SHA-256 digests. It returns an immutable tuple of validated checkpoint records
with `step`, `sha256`, and canonical `document_json` bytes. The
`expected_sha256s` argument is an explicit trust-boundary input for this
isolated validator. In the eventual full artifact API, readback may supply
that tuple from the envelope only after the envelope has passed its own
independently supplied outer digest check; this contract does not impose a
second out-of-band trust source on that future API. Slot digest equality is
checkpoint identity within the authenticated envelope, not release
provenance. The validator checks data only and does not instantiate or execute
a model.

The array contains exactly three slot objects in step order `0`, `128`, `256`.
Each slot has exactly these fields and types:

| Field | Type | Contract |
|---|---|---|
| `checkpoint` | JSON object | One DenseNetwork checkpoint document described below. |
| `sha256` | lowercase 64-character hexadecimal string | SHA-256 of the exact canonical bytes of `checkpoint`, alone. |
| `step` | JSON integer | Must equal both the ordered slot step and the document step. |

Each checkpoint document has exactly `format`, `version`, `step`, and
`layers`. `format` is the string `coding-adventures-dense`; `version` is the
JSON integer `1`; `step` is the matching integer `0`, `128`, or `256`; `layers`
is an array of exactly two layer objects. Every layer object has exactly
`activation`, `weights`, and `biases`. These are the standalone fields emitted
by `DenseNetwork.to_checkpoint()`; `DenseNetwork.from_checkpoint()` accepts
that data-only document shape.

Layer zero uses activation `tanh`, eight input rows and four output columns in
`weights` (an 8 by 4 array in `[input][output]` order), and four `biases`.
Layer one uses activation `linear`, four input rows and one output column in
`weights` (a 4 by 1 array in the same order), and one `biases` value. Each
weight and bias is a finite JSON number; booleans are not numbers for this
contract. The array and row lengths, exact fields, field types, activation
names, format, version, and repeated step values are all checked.

For each slot, the validator canonicalizes only its `checkpoint` document with
the artifact wire encoder, hashes those exact standalone bytes, and requires
the result to match both the slot `sha256` and the corresponding independently
supplied expected digest. A digest that is correct for a malformed shape does
not make that shape valid. The outer artifact digest remains a separate
envelope identity and is not substituted for any slot digest.

This slice fixes the checkpoint record contract only. Artifact-wide field
schema, specimen selection, provenance, source and wheel bindings, example
projection, and replay remain separate work.

## Export contract

Export is a pure operation over the completed comparison result plus explicit
source and wheel identity inputs. It selects the validation-preferred
eligible `tanh4` arm and seed 7, then copies only the declared artifact fields.
It must not train, refit the scaler, alter the selected arm, or recompute the
comparison. It emits benchmark-only status if no eligible arm qualifies.

Before returning, export validates required identities, parameter shapes,
finite values, fixed steps, ordered features, frozen scales, and the aggregate
32 KiB cap. A failed validation returns an error rather than a partial
specimen. Exporting twice from the same immutable run and identities yields
the same canonical bytes and digest.

## Read and replay contract

Readback accepts bounded bytes and an independently supplied expected digest.
Check the byte cap, nesting depth, collection counts, and string/number bounds
before constructing artifact objects. Reject invalid UTF-8, duplicate JSON
keys, extra or missing fields, noncanonical encoding, nonfinite numbers,
trailing or truncated input, and a digest mismatch. Do not normalize malformed
input into an accepted artifact.

Validate all structural and semantic constraints, including positive finite
scales, exact feature ordering and units, the allowed selected arm and seed,
layer shapes and activations, and the exact 0/128/256 checkpoint sequence.
Check each checkpoint digest against its exact canonical checkpoint bytes.
Malformed-but-rehashed inputs must still fail semantic validation; a valid
outer digest does not make altered fields acceptable. Bounds and exact versus
one-over-limit cases are part of the contract.

Offline replay uses only the artifact and injected pure collaborators. Apply
the frozen scaler and stored projection inputs, restore the step-256
checkpoint through `DenseNetwork.from_checkpoint`, and add the preceding T4
anchor back to each predicted residual. The replayed output must match both a
hand-computed oracle and the original in-memory specimen on the same ordered
evaluation keys, within absolute error `1e-8` degrees Celsius. Replay must not
require the source archive, a network, or a fit.

## Testable first slice

The first implementation slice is the pure artifact module and focused tests
using package-owned synthetic comparison data. Its fixtures must be small,
deterministic, and sufficient to exercise successful export/readback/replay
without accessing the UCI archive. Verify deterministic re-export, the exact
32 KiB boundary and one byte over, nesting and count bounds, duplicate and
extra keys, altered order/units/scales, wrong arm/seed/shape/activation/step,
bad checkpoint and outer digests, truncation, nonfinite values, and rehashed
malformed cases. Verify the offline replay against the independent scalar
oracle and the original specimen on identical keys.

Later public experiment and installed-command bindings provide source and
wheel hashes, UCI provenance, bounded byte input/output, and offline consumer
verification against matching installed wheels. Keep those host bindings at
the command edge behind narrow injected interfaces; do not give the reusable
artifact module ambient host authority. No dataset or reserved observation is
needed for the pure artifact tests.

## Interpretation

The artifact is one selected research specimen from one fixed comparison. Its
scores remain separate from family summaries and the strongest simple
baseline. It does not establish generalization, field readiness, release
authorization, or permission to redistribute weights. Preserve these limits
in consumer documentation and any later public experiment report.
