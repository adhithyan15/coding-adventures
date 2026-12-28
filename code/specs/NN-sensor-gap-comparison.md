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
difference. Rank complete validation horizons by decreasing excess, then
shorter horizon. Any failed seed, missing key in either role, or nonpositive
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
