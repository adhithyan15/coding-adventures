# Sensor-gap development diagnostic

The #23814 diagnostic accepts two bounded tuples of already paired-domain
signed-error records from a trusted caller. A signed error is the
reconstructed temperature minus its target in degrees Celsius. The candidate
is fixed to real-only tanh4 at seeds 7, 17 and 27. The caller supplies the
already locked strongest simple method as carry-forward, neighbor-change or
linear. The shared rules repeat the same error for all seeds where present.
Linear carries its admitted real, synthetic or mixed arm, and compares at the
same seed.

Only the original development schedule is admitted. Train uses starts
36/84/144 in blocks beginning 0/1776/3552. Validation uses the same
offsets in blocks beginning 5184/5808/6432. Horizons are 3/12/36 steps.
Each record identifies its role, seed and exact
`("uci374-indoor-v1", gap_start, offset)` key. Within each input tuple, order
is train before validation, seed ascending, then gap start and offset
ascending. Reject out-of-order, duplicate, extra or role-swapped keys,
unsupported seed and lock values, and malformed or nonfinite errors.
Each input has at most 918 rows. Signed errors are bounded to ±1,000°C
for this profile. Coverage is measured on the key intersection.
Missing records are allowed as diagnostic evidence. An explicitly failed
seed carries no candidate rows.

Report each role and horizon separately with 9/36/108 expected paired keys
per seed and the three observed per-seed counts. Metrics are present only
when all three seeds are paired for that role and horizon. Pool equal-sized
seeds to report both methods' signed bias, MAE and nearest-rank p95 of
absolute error, plus the mean paired candidate-minus-simple absolute-error
difference. Accumulate candidate absolute errors and negated simple absolute
errors together with one compensated sum before dividing by the paired count.
Rounding each pair's difference first, or subtracting the separately rounded
MAEs, can erase a residual when large terms cancel.

Rank complete validation horizons by decreasing excess, then shorter
horizon. Any failed seed, missing key in either role, or nonpositive
best excess makes selection ineligible. Retain incomplete coverage and
negative results. This stage never opens datasets or reports, receives raw
observations, accesses test history, predicts, trains, or emits stress recipes.

This is a local diagnostic contract for owned or previously admitted
development records. Authentication of source, checkpoint, scaler and lock
records, pinned development projection and real replay, recipe production
and any downstream training require subsequent work. The original v1
comparison and held-out decisions keep their existing contracts.

## Step-256 development admission

`admit_replay_inputs` accepts immutable `ReplayInputs` and separately
supplied trusted `ReplayPins`. Both identify the upstream verified prefix
assertion with series `uci374-indoor-v1`, train [0, 5184), validation
[5184, 6912), and one lowercase SHA-256 digest. The assertion must match the
trusted pin exactly. This operation accepts no source bytes or projected
rows. It cannot independently verify the asserted source, the loader,
masking or replay.

The inherited simple lock is carry-forward or neighbor-change with no arm,
or linear with its real, synthetic or mixed arm. The ordered checkpoint
roster contains real tanh4 seeds 7/17/27, followed only for a linear lock by
linear seeds 7/17/27 for that arm. Every record is tagged train and carries
exactly one step-256 `CheckpointSlot` with asserted passing parity. Require
the declared size and SHA-256 to match the bytes, the native v1 JSON header,
its finite 8→4→1 (tanh/linear) or 8→1 (linear) layer arrays, and the v1
canonical encoding. Apply the existing per-topology byte ceiling
`512 + 32 * parameter_count` before decoding. Decoding inspects bounded data
and creates no model. Scalers are ordered real first, then the distinct
linear arm if applicable, and are tagged train. Each uses the existing
`FeatureScaler` contract.

Compute each pin as SHA-256 over the UTF-8 JSON array
`["sensor-gap-development-replay-v1", kind, prefix, lock, records]`, with
compact separators, ASCII escaping and nonfinite values rejected.
`prefix` is `[series_id, [0, 5184], [5184, 6912], prefix_sha256]` and
`lock` is `[simple_family, simple_arm]` with absent arm encoded as null.
The three `kind` values and corresponding `records` arrays are:

- `"lock"` for the empty array.
- `"checkpoints"` for
  `[family, arm, seed, fit_role, step, parity, byte_count, byte_sha256]`
  records in roster order.
- `"scalers"` for `[arm, fit_role, means, scales]` records in scaler
  order. Means and scales use the existing normalized Python float spelling.

A caller's recomputed identity cannot substitute for a separately trusted
pin. The successful result retains the admitted records and the matching
pin record. No real pins, checkpoint restore, projected replay, inference,
training, recipe generation or release work is included in this slice.

## Verified development prefix projection

`project_verified_development_prefix(rows, trusted_prefix)` accepts an
exact tuple of 6,912 already projected `SensorRow` records. Reject any
other length before inspecting any row. Verify the series, contiguous
original steps, channel types and bounds, and the omission of T6 and RH_6
before comparing the canonical digest to a separately trusted
`DevelopmentPrefixIdentity`. This binds the supplied indoor rows, not the
original CSV bytes or a source archive.

The SHA-256 input starts with ASCII
`sensor-gap-development-prefix-v1\0uci374-indoor-v1\0` including the two
NUL bytes, followed by little-endian uint32 values 0, 5184, 5184 and 6912.
For each row, append the little-endian uint32 step, nine temperature cells,
then nine humidity cells. A cell is byte 00 for missing, or byte 01 followed
by its little-endian IEEE-754 binary64 bytes. Temperature and humidity
follow the existing task bounds of [-50, 60] °C and [0, 100] percent.
Preserve original binary64 values, including signed zero. An appended
suffix is never hashed or inspected. Reuse one 150-byte scratch buffer
for the row frames. Each channel can contain at most eight present
cells and one missing marker for room six, so a complete row uses at
most four step bytes plus twice 73 channel bytes. Validate the channels
in temperature-then-humidity order, pack their tags and values into the
buffer, and update the digest once per verified row using only the
written bytes. This leaves the v1 identity bytes and refusal order intact.

After verification, apply the existing task mask and baseline feature
projection on the 18 scheduled train and validation gaps. Use the fixed
assignments and the 36-step lookback purge. The anchor is the latest prior
observed T4 within the allowed context, usually the preceding step. For
the owned 84-step-start fixture with T4/RH_4 absent at 82 and 83, use step
81. Reject unknown T4 labels and unavailable observed anchors for any
of these windows. Return immutable, chronological, label-free projected
windows and separately keyed T4 label records. Projection receives
scrubbed targets. No model or simple-rule predictions are computed.

The corresponding upstream source is Candanedo's (2017) UCI Appliances
Energy Prediction dataset 374, DOI 10.24432/C5VC8G, CC BY 4.0. The
accompanying article is Candanedo, Feldheim and Deramaix (2017), DOI
10.1016/j.enbuild.2017.01.083. The indoor source profile excludes room-six
channels, timestamps, weather, appliance and lights fields from model
inputs. Source timezone stays UNKNOWN as documented by the indoor loader.
Owned fixtures validate this boundary. External source loading,
production pins, checkpoint replay, recipe generation and training are
outside this increment.

## Bounded native development replay

`replay_development_prefix(rows, inputs, pins)` first admits the minimal
replay records against separate trusted pins and verifies and projects the
supplied 6,912-row development prefix. Both checks finish before native
model work. Restore each admitted step-256 native checkpoint exactly once.
The real tanh4 roster always has seeds 7, 17 and 27. A locked linear
comparator adds its same-seed roster. Each model uses the existing
`FeatureScaler` transformation for its own arm on both development roles.

Pass only scaled eight-feature rows to a native prediction call, at most
306 rows per admitted model. Preserve step 256 before and after prediction.
Add each residual to its projected T4 anchor and subtract the separately
keyed T4 target. A shared carry rule returns that anchor. The shared
neighbor-change rule adds the projected median of observed temperature
changes, with the existing zero-change fallback. A shared prediction is
identical across seeds.

Return the existing paired diagnostic and one compact summary per restored
model, retaining train and validation counts and MAE where available. An
unavailable projection key remains missing and cannot qualify a horizon.
Bounded numeric transform or prediction failures and signed errors outside
the diagnostic envelope invalidate that model's lane. If either learned
method fails for a seed, exclude that seed from both paired streams and
report it to the diagnostic. Preserve the surviving per-model summaries.
Invalid admission, source projection, restore or structural invariants
raise an error. Only numeric failures inside the existing scaler and native
prediction calls become lane failures. Other failures propagate.

This slice uses owned fabricated rows and native-format checkpoints only.
There is no fitting, native training, file access, full profile loading,
external data authentication, recipe production or release work.

## Paired stress recipe revision 1

`produce_paired_stress_recipe(diagnostic)` treats the caller's
`DevelopmentDiagnostic` as development evidence. This stage checks its
structure and consistency without attesting to source or model provenance.
Require the six fixed role/horizon summaries in order and exact per-seed
coverage bounds. A complete summary has finite metrics, signed bias within
its MAE, and paired excess consistent with the MAE difference within
1e-12 °C for binary64 rounding. Validate the simple lock, failed seeds,
validation ordering, and selection against the recorded complete summaries.
An honestly failed, missing or nonpositive result returns no recipe. Invalid
or inconsistent evidence is rejected before calling the generator.

For complete coverage, the candidate and a learned linear comparator use
`N = 3 * expected_per_seed` absolute errors. A shared carry-forward or
neighbor-change comparator repeats each key's error across the three seeds.
Repeating every sorted error equally preserves the mean and nearest-rank
percentile, so use `N = expected_per_seed` for that comparator. For each
method, the nearest-rank p95 index is `k = (19 * N + 19) // 20`. At least
`N - k + 1` absolute errors are greater than or equal to p95, so require
MAE to be at least `p95 * (N - k + 1) / N`, allowing the existing
1e-12 °C rounding tolerance. Validate this after the finite, bias, and
paired excess checks and before generation.

Keep the `_bounded` numeric type guard expressible to the project mypy rules:
accept only values whose exact built-in type is `int` or `float` before the
existing chained range comparison. This preserves the rejection of booleans,
subclasses, and foreign values, as well as the existing boundary, NaN,
infinity, and large-integer comparison behavior. This is a typing-only
clarification with no intended acceptance or recipe-byte change.

Map selected horizons 3, 12 and 36 to starts 36, 84 and 144. Use the selected
training candidate bias only to set pulse sign: positive for underprediction
or zero, negative for overprediction. The stress member has one T5 pulse in
room index 4 for one step at the chosen gap start with magnitude ±1000 m°C.
The neutral member has no pulse. Both use noise 30 m°C and T4/RH_4 dropouts
at steps 82 and 83. For a gap starting at 84 the latest observed T4 anchor is
81. Later thermal feedback follows the task generator and does not represent
additional injected pulses.

Each recipe contains one train pair and two validation pairs. Every member
has 192 rows. Twins share their group seed and building vector. The three
groups use independently fixed nonuniform vectors, outside the original
comparison panels:

| Group | Role | Seed | Temperature offsets (m°C) | Humidity offsets (m%) |
| --- | --- | --- | --- | --- |
| train-4101 | train | 4101 | -800,-550,-300,-50,200,450,700,950,1200 | 1200,1050,900,750,600,450,300,150,0 |
| validation-4102 | validation | 4102 | 900,700,500,300,100,-100,-300,-500,-700 | -1300,-1100,-900,-700,-500,-300,-100,100,300 |
| validation-4103 | validation | 4103 | 350,-650,1000,-150,700,-950,150,1150,-400 | 500,-950,1300,-450,1700,-1250,150,-1550,850 |

Member IDs are
`gap-stress-v1-h{horizon}-{positive|negative}-{group_id}-{neutral|stress}`.
Preserve group roles directly; no five-series splitter or TEST assignment.

Return `PairedStressRecipe(canonical_json, sha256)`. The encoding is
compact sorted-key UTF-8 JSON with ASCII escaping and no trailing newline.
The top-level fields are `recipe_revision` (1), `generator` (object with
`name` set to `sensor-gap-task` and `version` set to 1), `selection`,
`limits` and `groups`. The `selection` fields are `horizon_steps`,
`gap_start_step` and `pulse_millicelsius`. The `limits` fields are
`series` (6), `rows_per_series` (192), `total_rows` (1152),
`event_records_per_series` (3), `event_step_applications_per_series` (5),
`total_event_records` (15), `total_event_step_applications` (27) and
`recipe_bytes` (16384).

Groups are in table order. Each group contains `group_id`, `role`, `seed`,
`rows_per_series`, `temperature_offsets_millicelsius`,
`humidity_offsets_millipercent`, `noise_millicelsius`,
`dropout_events` (channel/start/duration arrays),
`t4_outage_threshold_millicelsius` (null), and `members`. Members are neutral
then stress, with fields `variant`, `series_id`, `pulses`
(room/start/duration/magnitude arrays), and generator-derived `source_id`.
Those explicit fields reconstruct the same `GeneratorConfig` for
`generate_fixture`. The returned SHA-256 binds the recipe bytes; no raw
rows, targets, activations, error vectors, or per-step logs are embedded.

The recipe tests a possible failure mode on synthetic controls. Real
installed development replay and production publication remain separate
gates.

For each complete horizon, use the same method-specific sample count for
the upper bound. At least `k` absolute errors are no greater than p95 and
the remaining absolute errors are capped at 1000 °C, so MAE cannot exceed
`(k * p95 + (N - k) * 1000) / N`. Apply the existing absolute rounding
tolerance and check finite values, bias and paired excess, lower bounds,
and upper bounds in that order. Accepted diagnostics retain the same
selection and recipe bytes. These checks establish summary consistency
without reconstructing or authenticating the individual errors.

For each complete method summary, a p95 of `q` implies at least one
absolute error of size `q` or greater. The other errors can cancel that
error by at most their total magnitude. Using the same method-specific
`N`, require `abs(bias) + MAE >= 2 * q / N` with the existing tolerance
of 1e-12 °C. Apply this necessary consistency check after the existing
p95/MAE checks, before ranking or generation. A single nonzero error in
a three-step shared baseline must therefore have a nonzero signed bias.
