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
