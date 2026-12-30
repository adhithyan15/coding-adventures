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

Count an exact ASCII string's UTF-8 bytes from its length without allocating
an encoded copy or walking its characters in Python. Check each string once
before writing its canonical JSON token. Non-ASCII strings retain bounded
UTF-8 byte counting and surrogate rejection. Escape expansion still counts
toward the aggregate wire cap. After that validation, a string of at least
32 characters consisting entirely of unescaped ASCII from 0x20 through 0x7F
(excluding quote and backslash) is emitted in chunks of at most 1024 bytes.
The quotes and every payload chunk pass through the existing aggregate cap.
Short strings and strings containing escapes or non-ASCII characters keep
the same canonical emission rules and validation order. The writer reuses a
single fixed lookup table for the seven short JSON escapes. It does not
construct a lookup table for each string written. Other control characters
still use lowercase four-digit escapes, and other valid Unicode is emitted
as UTF-8 subject to the existing limits.

An input whose type is exactly `float` is checked for finiteness before
the writer emits its built-in representation as one token through the
aggregate byte cap. CPython's JSON encoder uses that same representation
for finite floats, preserving signed zero and exponent spelling without a
separate JSON encoder call. Boolean values retain their own JSON literals.

The reader retains its lexical, canonical, and digest checks. During lexical scanning, advance across each contiguous run
of unescaped ASCII from 0x20 through 0x7F, excluding the quote and
backslash, using its matched span as its UTF-8 byte count. The scanner
does not copy the run or UTF-8 encode its individual characters. At
non-ASCII characters, control characters, escapes and closing quotes, use
the existing checks and refusal order. This does not relax the string or
aggregate byte caps or change accepted wire bytes.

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

## In-process export binding

The installed `sensor-gap-bench` application may bind one already assembled
`ArtifactExportState` to the pure exporter through
`sensor_gap_bench.artifact_export.export_to_sink(state, *, authorize, sink)`.
The module has no default authorizer or sink and performs no file, network,
clock, environment, or standard-stream access.

`authorize` is a required injected callable with the narrow signature
`(ArtifactExportMetadata, ArtifactDevelopmentExample) -> bool`. It receives the
exact metadata and owned label-free example carried by `state`; the binding
does not infer either value from a command line, comparison report, or ambient
source. Only the literal boolean `True` allows emission. A denial or invalid
authorizer result raises before the sink is called.

The binding delegates selection, state validation, canonical encoding, and
digest calculation to `sensor_gap_comparison.export_artifact`. A
`benchmark-only` result is returned unchanged and does not call the authorizer
or sink. For an `exported` result, the binding requires the existing validated
artifact object, calls `authorize` once, then calls the required injected
`sink(document_json, sha256)` once with the existing immutable canonical
bytes and digest. It returns the same `ArtifactExportResult`. It does not
re-encode, re-hash, retry, or claim that an authorizer or sink is a production
provenance authority. A sink failure propagates without a retry. This is an
application-edge composition seam; an approved production authorizer and
scoped storage capability remain separate work.

## Caller-pinned build authorizer

`sensor_gap_bench.artifact_export.bind_build_authorizer` accepts independent
keyword-only `expected_source_sha256` and `expected_wheel_sha256` pins plus a
required `permission(metadata, development_example) -> bool` callable. Each
pin must be an exact lowercase 64-character SHA-256 string; malformed pins or
a non-callable permission are rejected when binding is created. The function
returns an authorizer with the same two-argument shape consumed by
`export_to_sink`.

For each authorization request, the returned callable first requires an exact
`ArtifactExportMetadata` record, then requires its source and wheel digest
claims to be exact lowercase SHA-256 strings equal to the two independently
supplied pins. A malformed or mismatched claim returns `False` without calling
`permission`. Only literal `True` from `permission` authorizes. The existing
`export_to_sink` skips authorization for benchmark-only results, so no
permission callback occurs in that case.

The pins are caller-supplied trust inputs and remain separate from the
metadata claims they check. This helper does not derive pins from metadata,
hash arbitrary bytes, open paths, inspect wheels, or attest that supplied
metadata describes a real build or dataset. A caller must establish the pin
values and permission policy independently. No signing, network, clock, file,
or other host capability is introduced.

## Pre-held-out run snapshot projection

`sensor_gap_comparison.artifact_snapshot.snapshot_export_state` projects an
already computed, immutable development/validation snapshot into the input
shape accepted by `export_artifact`. Its keyword-only inputs are:

* `attempts`: a tuple of exactly 18 `UciCandidateAttempt` values, covering
  arms `real`, `synthetic`, and `mixed`, families `linear` and `tanh4`, and
  seeds `7`, `17`, and `27` exactly once;
* `validation_scores`: a tuple of at most 24 `UciScoreRecord` values;
* `arm_reports`: exactly three `UciArmReport` values in canonical arm order;
* `development_example`: an explicit `ArtifactDevelopmentExample`;
* `metadata`: explicit `ArtifactExportMetadata`.

The score tuple is role-screened before reading any other score field. Every
entry must be the exact score record type and have split `validation`; any
other split tag is rejected before family, arm, seed, summary, tail, or metric
fields are inspected. No held-out role is accepted. After that preflight,
score records must be from the two shared simple controls or the fixed linear
and tanh4 families, with fixed arm and seed names and 153-row finite,
nonnegative summary metrics. A metric must have exact type `int` or `float`
(booleans are rejected), convert to a finite binary64 value without overflow,
and be nonnegative. The fixed attempts and scores must agree on
successful model arm/family/seed identities. The snapshot function only
projects bounded records; it does not train, refit, run a model, make a
prediction, or compute a score.

The snapshot pools the three fixed-seed MAEs for each shared simple control and
each eligible model arm/family with the same bounded binary64 mean used by the
artifact exporter. It converts the admitted MAEs to binary64 and uses
`math.fsum` divided by three. If the sum overflows, it divides the exact sum
of those binary64 values by three before rounding once. Every admitted triple
therefore has a finite pooled MAE. The existing UCI `_family_eligible` and
`_lock_validation` helpers preserve family eligibility, parameter-count, and
ASCII tie ordering. The returned
`ArtifactExportState` contains the original tanh4 attempt and validation
record objects in canonical arm/seed order, the three original typed scalers,
the derived `ArtifactBaselineLock`, and the exact caller-supplied example and
metadata. It does not inspect comparison-report fields, read a loader or
report example, or use test-role values.

This is a projection of explicitly supplied typed values, not proof that the
attempts, scalers, scores, baseline lock, example, or provenance metadata came
from the same run. The caller remains responsible for assembling a coherent
snapshot and for separately authorizing any artifact export. Owned synthetic
fixtures are sufficient to test the projection and its no-eligible-family
fallback.

## Owned development producer

`sensor_gap_comparison.run_uci374_development_artifact_v1` is a separate
development-only producer. Its keyword-only gap inputs are `real_train_gaps`,
`synthetic_train_gaps`, and `validation_gaps`; each is a tuple of exactly nine
`DevelopmentGapWork` records with one gap of each length `3`, `12`, and `36`
for each block `0`, `1`, and `2`. Every record in the first two tuples has role
`train`; every validation record has role `validation`. Both `series_id` and
`source_id` must start with `owned-synthetic-`. The producer assembles the
three fixed arms exactly as the existing runner does:
`real=real_train_gaps`, `synthetic=synthetic_train_gaps`, and
`mixed=real block 0 + synthetic block 1 + real block 2`.

The other keyword-only inputs are `projector`, `candidate_factory`, `scorer`,
an explicit `ArtifactDevelopmentExample`, and `ArtifactExportMetadata`. The
projector supplies only `fit_scaler` and `transform`; the producer consumes
already projected records and never calls `project_gap`. The candidate factory
and scorer follow the existing UCI runner collaborator interfaces. The
implementation shares the same training-and-validation phase used by
`_run_profile`, exactly once, preserving candidate order, train scaler,
update and checkpoint rules, validation scoring, and family/seed eligibility.
It immediately converts that phase's original attempt, validation score, and
arm report records with `snapshot_export_state` and returns
`ArtifactExportState`.

The entry does not accept source bytes or a profile, and does not call the UCI
loader, synthetic fixture generator, `_run_profile`, the complete UCI runner,
or any held-out role path. It fits and scores only the caller-supplied owned
train and validation gaps through the existing collaborators. The ownership
prefix is a caller claim, not proof of where values came from. This producer
does not attest that values came from one run or that metadata authorizes a
build or dataset provenance.

## Owned development gap preparation v1

`sensor_gap_comparison.prepare_uci374_development_gap_v1` prepares one
`DevelopmentGapWork` from explicit caller-owned synthetic rows. Its keyword-only
inputs are `role`, `block`, `start`, `length`, `rows`, `source_id`, and
`projector`. The role is checked first and must be exactly `train` or
`validation`, before any row field is read or the projector is inspected.

`block` is an exact integer in `[0, 2]`; `length` is one of `3`, `12`, or `36`;
`start` is an exact integer at least `36`; and `start + length` is at most
`10000`. Booleans are not integers for these inputs. `rows` is an immutable
tuple containing exactly `start + length` exact `SensorRow` records. They form
one contiguous zero-based series, and the series ID and `source_id` each use
the task ID grammar `[A-Za-z0-9][A-Za-z0-9._-]{0,63}` and begin with
`owned-synthetic-`. Extra rows after the requested gap are rejected.

The function constructs the canonical independent assignment for that one
role: `first_step=0`, `stop_step=start + length`,
`valid_gap_start_min=36`, and
`valid_gap_start_max=stop_step - 3`. It then delegates masking, label
scrubbing, anchor selection, feature projection, and simple baseline
predictions to the existing `_make_gap` path. The projector must supply
`project_gap`; no profile, fixture generator, loader, comparison runner, or
held-out role is used. The role and owned ID prefixes are caller claims. This
API does not attest that row values were generated synthetically or that any
source or model provenance is genuine.

## Whole envelope v1

The whole-envelope API is
`read_validated_artifact(data: bytes, *, expected_sha256: str)`. It first
passes the outer bytes and independently supplied digest to `read_artifact`,
then validates the exact schema below, then validates the checkpoint triplet.
The slot expected-digest tuple comes from the envelope only after its outer
digest passes; no second out-of-band artifact identity is required. Return an
immutable `ValidatedArtifactEnvelope` carrying the exact canonical envelope
bytes as `document_json`, its verified `sha256`, and the immutable typed
checkpoint triplet as `checkpoints`.

The internal exact-field check returns the same validated plain built-in
mapping as `dict[str, object]`. Envelope and nested records use that guarded
mapping after the existing exact type, count, and key checks. This is an
internal typing contract; it adds no parsing, field, or validation behavior.

The canonical JSON root has exactly these fields:

| Field | Type and fixed contract |
|---|---|
| `artifact_version` | JSON integer `1`. |
| `source` | Exact object `{comparison_identity, preprocessing_identity, source_sha256, wheel_sha256}`. Identities are the fixed v1 comparison and preprocessing strings. Both hashes are lowercase 64-character SHA-256 hex. |
| `dataset` | Exact source/provenance object described below. |
| `split` | Exact object `{training, selection, development}` with values `train`, `validation`, and `development`, respectively. |
| `generator` | Exact object `{identity, version}` with identity `sensor-gap-task/synthetic-v1/panel-v1` and JSON integer version `1`. |
| `masked_channels` | Exact ordered array `["T4", "RH_4"]`. |
| `feature_order` | Exact eight-name array listed below. |
| `feature_units` | Exact eight-unit array aligned by index with `feature_order`. |
| `scaler` | Exact object `{means, scales}`; each is an eight-number array. Means are finite. Scales are finite positive normal binary64 values. |
| `residual` | Exact object `{formula, anchor, unit}` with values `T4 - preceding_T4`, `preceding_T4`, and `degC`. |
| `specimen` | Exact object `{family, arm, seed, widths, activations}` with `tanh4`, arm `real`, `synthetic`, or `mixed`, JSON integer seed `7`, widths `[8, 4, 1]`, and activations `[tanh, linear]`. |
| `comparison` | Exact object `{specimen_mae_c, family_mean_mae_c, strongest_simple_baseline}`. The first two are nonnegative finite numbers. The family mean must be at least the specimen (seed-7) MAE divided by three and rounded to binary64, the lower bound for a mean of three nonnegative seed MAEs. The baseline is exact `{family, mae_c}`, with family `carry-forward`, `neighbor-change`, or `linear`, and nonnegative finite `mae_c`. These three values remain separately named. |
| `evaluation` | Exact object `{identity, split}` with identity `owned-synthetic-development-v1` and split `development`. |
| `development_example` | One owned, label-free projection input described below. Its series ID must start with `owned-synthetic-`; this explicit development input is supplied separately and never copied from `UciComparisonReport.example`. |
| `checkpoints` | The validated step-0/128/256 checkpoint triplet defined above. |

The dataset object has exactly `dataset_id`, `member_name`, `member_bytes`,
`member_sha256`, `archive_sha256`, `citation`, `article_doi`, `source_uri`,
`license_uri`, `timezone`, and `modifications`. Bind dataset ID `374`, member
`energydata_complete.csv`, member byte count `11979363`, citation
`Candanedo (2017), UCI DOI 10.24432/C5VC8G`, article DOI
`10.1016/j.enbuild.2017.01.083`, UCI dataset source URI
`https://archive.ics.uci.edu/dataset/374/appliances+energy+prediction`, and
CC BY 4.0 URI `https://creativecommons.org/licenses/by/4.0/`. The member and
archive hashes are exactly
`2820bf712ad0275cb18b85a05250926100d8e65ebb9f4d2d016ca91ea152a25d` and
`2fccf354445d886e7917620b0195db1f3e3e34d5a067a93b844694a4c561255a`,
respectively. `timezone` is exactly `UNKNOWN`. `modifications` is the exact
ordered string array:

1. `Canonical CSV member bytes verified before parsing.`
2. `Loaded source rows [0, 8640) in original order without rounding.`
3. `Excluded outdoor T6 and RH_6 from indoor sensor rows.`
4. `Excluded weather, appliance and lights columns from task features.`
5. `Source timestamps are naive text; timezone is unknown.`

`feature_order` is exactly `preceding_T4`, `elapsed_steps`,
`median_temperature_change`, `median_humidity_change`, `T5_change`,
`T3_change`, `RH_5_change`, `temperature_change_mad`. `feature_units` is
exactly `degC`, `steps`, `degC`, `percent`, `degC`, `degC`, `percent`, `degC`.
Numeric arrays reject booleans. Scales are at least the smallest normal
positive binary64 value.

The development example object has exactly `series_id`, `gap_start_step`,
`gap_steps`, `masked_channels`, `anchor`, and `features`. `gap_start_step` is
a JSON integer at least `36`; `gap_steps` is integer `3` and the exclusive
stop `gap_start_step + 3` is at most `10000`. Masked channels equal the root
mask, and `features` has exactly three entries. `series_id` uses the task ID
grammar `[A-Za-z0-9][A-Za-z0-9._-]{0,63}` and starts with
`owned-synthetic-`. `anchor` is exact
`{series_id, step, temperatures_c, humidities_percent}`; both IDs match and
`step` is a JSON integer in `[gap_start_step - 36, gap_start_step)`. A future
projection adapter assigns this owned example to the validation group with
`first_step=0` and `stop_step=gap_start_step + 3`; this represents development
work and does not select or read the held-out test role. The two anchor
channel arrays each have nine finite-number-or-null entries in T1-through-T9
and RH1-through-RH9 order. Anchor T4 at temperature index 3 is finite and in
`[-50, 60]` degrees Celsius.

Each feature entry is exact `{neighbors, preceding_t4_c, elapsed_steps}`.
`neighbors` is a 14-entry finite-number-or-null array ordered T1, T2, T3, T5,
T7, T8, T9, RH1, RH2, RH3, RH5, RH7, RH8, RH9. `preceding_t4_c` is finite;
`elapsed_steps` is a positive JSON integer. Each feature's preceding T4 equals
anchor temperature index 3, and its elapsed distance is
`gap_start_step - anchor.step + feature_index`. Temperature neighbors and
`preceding_t4_c` are in `[-50, 60]` degrees Celsius; humidity neighbors are in
`[0, 100]` percent. No T4 gap label or serialized target is allowed. These
inputs retain the observed neighbors, preceding T4,
elapsed distance, and anchor channels required to reconstruct the masked
development `MaskedExample` and its anchor for a later projection/replay
slice, without embedding a public or held-out example.

All objects in the root schema and its nested records have exact field sets;
arrays have the stated fixed counts and order. Compare container counts and
key types before constructing key sets. Reject unknown fields, wrong types,
nonfinite values, wrong identities, wrong units, nonpositive scales, changed
order, changed model shape, and malformed checkpoint slots. Keep the
32-KiB/canonical-byte cap from the wire contract.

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

## Pure specimen export v1

The pure export API is `export_artifact(state: ArtifactExportState) ->
ArtifactExportResult`. The frozen `ArtifactExportState` contains these exact
fields and types: `attempts: tuple[UciCandidateAttempt, ...]`,
`validation_scores: tuple[UciScoreRecord, ...]`,
`arm_scalers: tuple[tuple[str, FeatureScaler], ...]`,
`baseline_lock: ArtifactBaselineLock`,
`development_example: ArtifactDevelopmentExample`, and
`metadata: ArtifactExportMetadata`. `attempts` is an immutable tuple of
the existing `UciCandidateAttempt` records, restricted to all three arms
(`real`, `synthetic`, `mixed`) crossed with all fixed seeds `(7, 17, 27)` for
candidate `tanh4`; a missing or duplicate arm/seed entry is invalid.
`validation_scores` is an immutable tuple of existing `UciScoreRecord` values
for the `validation` split and `tanh4` family only. Each score is tied to one
arm and seed and has the existing 153-row `ScoreSummary`. Scores for a failed
attempt are invalid, and every successful attempt has exactly one score.
`arm_scalers` is the immutable ordered three-tuple of `(arm, FeatureScaler)`
for those same arms. These are frozen training scalers from the run; export
does not fit or modify them.

`ArtifactBaselineLock` has exactly `family: str` and `mae_c: float` and is a
validation-only record for the
strongest simple baseline, with family `carry-forward`, `neighbor-change`, or
`linear` and a nonnegative finite validation MAE. It is passed separately so
export does not inspect a comparison report or any test-role field.
`ArtifactDevelopmentExample` has exactly `series_id: str`,
`gap_start_step: int`, `anchor: SensorRow`, and
`features: tuple[ModelFeatures, ModelFeatures, ModelFeatures]`. It is a frozen
label-free record. `anchor` is one existing immutable
`SensorRow`; `features` is an immutable three-tuple of existing
`ModelFeatures`. It has no target or label-availability fields and is supplied
independently of the comparison run's example trace. The envelope adapter
serializes just the observed anchor channels, neighbors, preceding T4, and
elapsed steps already described in the schema.

`ArtifactDatasetProvenance` has exactly the dataset fields named in the
envelope schema: `dataset_id`, `member_name`, `member_bytes`, `member_sha256`,
`archive_sha256`, `citation`, `article_doi`, `source_uri`, `license_uri`,
`timezone`, and `modifications`. `modifications` is an immutable tuple of five
strings. `ArtifactExportMetadata` has exactly `source_sha256: str`,
`wheel_sha256: str`, and `dataset: ArtifactDatasetProvenance`. The pure
exporter validates the
hash syntax and the pinned v1 attribution values through
`read_validated_artifact`; it does not load or attest the source archive or
installed wheel. These explicit values are provenance inputs, not proof of
authorization or weight redistribution rights.

An arm is eligible only when all three of its fixed `tanh4` seed attempts
have status `success` and matching validation scores. Each seed validation MAE
is a finite nonnegative binary64 value. Compute the pooled arm MAE with
`math.fsum` of the three MAEs divided by three. If `math.fsum` raises
`OverflowError`, divide the exact sum of the same three binary64 values by
three before rounding once to binary64. This mean is at most the largest seed
MAE, so an eligible arm still has a finite score when its sum overflows.
Select the minimum using the existing UCI selection key `(pooled MAE, parameter count,
family ASCII, arm ASCII)` with family `tanh4` and parameter count `41`, which
preserves the runner's validation tie order. If no arm qualifies, return
`ArtifactExportResult(status="benchmark-only", artifact=None)`; this path
does not create a partial envelope. Otherwise export the selected arm's seed
7 checkpoint triplet and its seed-7 validation MAE, selected arm's pooled
family MAE, and separately supplied strongest simple baseline validation MAE.
The seed-7 checkpoint slots must be existing `CheckpointSlot` instances at
steps `0`, `128`, and `256`, with `parity="pass"`, matching canonical byte
counts, and digests verified against their exact `document_json`. Preserve
those exact standalone checkpoint bytes and digests in the envelope.

Success returns `ArtifactExportResult(status="exported", artifact=...)`,
where the frozen result fields are `status`, `artifact`, `selected_arm`,
`specimen_mae_c`, and `family_mean_mae_c`. `selected_arm` is the selected
three-seed family, `specimen_mae_c` is its seed-7 validation MAE, and
`family_mean_mae_c` is the three-seed validation mean. For benchmark-only,
`artifact`, `selected_arm`, `specimen_mae_c`, and `family_mean_mae_c` are all
`None`. Export has no file, clock, network, or environment access; it performs
no training, refitting, projection, model execution, or scoring. It builds the
canonical envelope from these explicit inputs and calls
`read_validated_artifact` on the bytes before returning. The operation is
therefore a pure serialization and validation boundary, not a public source,
wheel, selection-lock, or replay authorization gate.

## Read and replay contract

Readback accepts bounded bytes and an independently supplied expected digest.
Check the byte cap, nesting depth, collection counts, and string/number bounds
before constructing artifact objects. Reject invalid UTF-8, duplicate JSON
keys, extra or missing fields, noncanonical encoding, nonfinite numbers,
trailing or truncated input, and a digest mismatch. Do not normalize malformed
input into an accepted artifact.

The structural scan may consume the existing ASCII number alphabet in one
bounded match, stopping at the first other character or after 129 characters.
The 129th character is enough to refuse an overlong token before JSON parsing.
The match advances by index without extracting the lexeme or scanning the
remaining input. JSON grammar, finite-value checks, and canonical encoding
continue to determine whether a scanned token is accepted.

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

## Pure replay API v1

This slice exposes
`replay_artifact(data: bytes, *, expected_sha256: str) -> ArtifactReplayResult`.
It first calls `read_validated_artifact` with the independently supplied outer
digest. It reconstructs one temporary label-unavailable `MaskedExample` only
from the returned envelope's explicit owned `development_example`: the three
stored `ModelFeatures`, gap length 3, mask `("T4", "RH_4")`, split
`validation`, and targets `(None, None, None)` with availability
`(False, False, False)`. It reconstructs the stored immutable `SensorRow`
anchor and derives a canonical validation-compatible `SplitAssignment` with
`first_step=0`, `stop_step=gap_start_step + 3`, purge minimum `36`, and
eligible maximum `gap_start_step`. The series ID remains the owned synthetic
ID in the envelope. It then calls existing `project_gap` and `transform` with
the frozen selected-arm scaler, restores only the validated step-256
checkpoint using `DenseNetwork.from_checkpoint`, predicts the three scaled
rows, and adds the preceding T4 anchor to each finite predicted residual.
This represents the separately owned development example as a validation
compatible projection call; it never selects or reads any real test role.

`ArtifactReplayResult` is frozen and has exactly `keys`, `residuals_c`, and
`temperatures_c`. `keys` is the immutable ordered three-tuple
`((series_id, gap_start_step, 0), (series_id, gap_start_step, 1),
(series_id, gap_start_step, 2))`; each numeric tuple has three finite floats.
Replay requires no report, source archive, ambient state, network, training,
refitting, or scoring. The implementation returns only the ordered model
outputs and does not claim an actual-source, installed-wheel, or host replay
qualification.

### Replay the outer artifact envelope once

`replay_artifact` verifies the outer artifact digest and canonical JSON once,
then completes the existing envelope and checkpoint-triplet validation before
restoring the selected checkpoint. Share the one validated parsed document
with replay so the outer bytes are not authenticated and parsed again. Keep
the standalone checkpoint decode, checkpoint semantics, wire and error
behavior, and public return shape unchanged. This change adds no authority,
source, or replay capability.

The outer-read change retained the separate selected-checkpoint decode. When
replay completes the ordered triplet validation, all three embedded checkpoint
documents have passed their shape, semantic, and canonical-byte digest checks.
Replay can then pass the exact step-256 document from the authenticated outer
parse to the native checkpoint restore without decoding its canonical bytes
again. Standalone artifact reading and triplet validation retain their public
contracts. Replay retains its wire format, digest checks, refusals, and returned
values.

## Installed artifact replay command v1

The installed command route is
`sensor-gap-bench artifact replay --file FILE --sha256 DIGEST`, where `DIGEST`
must be exactly 64 lowercase hexadecimal characters. Reject malformed digest
syntax and all other argument shapes before opening a file. Reuse the
application's injected selected-file reader and output/error writers; the
file is opened read-only as one regular file. Read at most 32 KiB plus one
sentinel byte in chunks no larger than 64 KiB. Reject a one-byte-over input
before calling the replay API, and preserve the existing 16 MiB UCI member
reader and all existing routes unchanged.

After a bounded read, pass the bytes and digest to `replay_artifact`. Its
existing `read_validated_artifact` path compares the actual bytes to the
independently supplied digest before schema parsing or model restoration; the
host edge does not compute a duplicate digest. A mismatch, read denial,
malformed artifact, replay failure, or report-size failure emits no success
bytes and uses one fixed payload-blind diagnostic. On success, emit one
canonical JSON object and a newline, at most 256 KiB total, with exact fields
`command` set to `artifact-replay`, `schema_version` set to `1`, and ordered arrays
`keys`, `residuals_c`, and `temperatures_c` from `ArtifactReplayResult`. Do
not print the path, digest, checkpoint bytes, parameters, or provenance. The
route makes no actual-source, installed-wheel authorization, or release
claim.

## Static field typing continuation

The pure artifact module keeps its validated wire numerics as `float` values,
its replay result as exact three-element tuples, and validated checkpoint steps
as the closed set `0`, `128`, and `256`. Runtime validation remains responsible
for rejecting malformed values; static annotations describe these already
validated shapes without changing accepted bytes or replay behavior.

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
