# NN — UCI 374 indoor profile v1

## Purpose and scope

This specification adds one bounded real-data profile to the existing
`sensor_gap_task` mechanics. It covers only the first 8,640 records of the
already extracted canonical `energydata_complete.csv` member from UCI
Appliances Energy Prediction dataset 374. It does not train a model, claim
real-world quality, certify model or weight rights, or describe this single
house as a population of buildings or sensor failures. Estimates remain
separate from measurements and have no actuation role.

Citation: Candanedo (2017), UCI DOI 10.24432/C5VC8G; article by Candanedo,
Feldheim and Deramaix (2017), DOI 10.1016/j.enbuild.2017.01.083. The UCI
dataset page states CC BY 4.0. Retain attribution, license URI, provenance,
transformation notes and the fact that timezone is unspecified. The archive
SHA-256 is pinned as provenance metadata only: this loader receives CSV member
bytes and does not verify an archive. UCI's derived/interpolated weather fields
are excluded pending separate rights and leakage review.

## Public loader contract

Expose `load_uci374_indoor_v1(csv_bytes: bytes) -> IndoorProfile` from
`sensor_gap_task`. The argument must be the caller-supplied bytes of the
already extracted canonical CSV member. The reusable package performs no ZIP
handling, path or filesystem access, network access, or other host service.
Reject inputs over 16 MiB before hashing. Require exactly 11,979,363 bytes and
SHA-256
`2820bf712ad0275cb18b85a05250926100d8e65ebb9f4d2d016ca91ea152a25d` for the
entire member, including rows and columns that are not loaded. Reject wrong
length or digest before decoding or parsing. The pinned archive digest
`2fccf354445d886e7917620b0195db1f3e3e34d5a067a93b844694a4c561255a` is source
provenance, not a claim checked by this byte-only API.

After member identity checks, use the owned `csv-parser` dependency and its
existing text parser contract. Validate the exact 29-field canonical header
and validate every complete source record before selecting features. This
loader's source-specific checks do not change the existing 2 MiB fixture CSV
parser or its public behavior. The source has 19,735 records; load exactly the
first 8,640 in source order and preserve the nominal ten-minute row spacing.
Preserve compact timestamp metadata as the exact first and last 19-ASCII-byte
source timestamp strings, `2016-01-11 17:00:00` and `2016-03-11 16:50:00`,
plus the 600-second interval and row steps. Validate every one of the 8,640
source timestamps against the naive sequence beginning at the first timestamp
with 600 seconds per row. The stored timezone string is exactly `UNKNOWN`; do
not infer UTC, offsets, or daylight-saving behavior. Do not retain a redundant
collection of all 8,640 source timestamp strings. Parse the 16 indoor sensor values as finite binary64 values in their declared Celsius and percent units without
rounding to milli-units. Validate all source row cells, including unused
weather, appliance and lights columns, before projection. Those unused values
are not stored as model features. Reject malformed rows, malformed numeric
cells and non-finite values.

## Frozen profile and task mapping

`IndoorProfile` is a frozen typed result containing dataset and source identity,
attribution and license metadata, transformation notes, the 8,640 ordered
`SensorRow` records, and exactly three `SplitAssignment` records. Its public
metadata identifies dataset 374, the canonical member name, exact member byte
length and digest, archive digest as provenance, citation/DOIs, CC BY 4.0 URI,
source row range `[0, 8640)`, ten-minute nominal interval and `UNKNOWN` timezone.
The `first_timestamp` and `last_timestamp` fields preserve exactly those two
19-byte ASCII strings. The profile is an ingestion record, not a claim that
downstream model weights are cleared for release.

Map canonical columns `T1` through `T9` and `RH_1` through `RH_9` to the
existing `SensorRow` channel tuples, preserving parsed binary64 precision.
Feature eligibility follows NN sensor-gap task v1: use indoor sensors only;
`T6` and `RH_6` are present in the source and validated but map to `None` in
the room-six slots and are excluded from features. `T4` and `RH_4` stay in
observed rows for target and mask construction. Exclude date, weather,
appliances and lights from feature data. No imputation or synthetic truth is
created.

Call the existing `split_chronologically` exactly once on the complete 8,640
row profile. The assignments are train `[0,5184)`, validation `[5184,6912)`,
and test `[6912,8640)`. With the existing 36-step purge, eligible gap starts
begin at 36, 5220 and 6948 respectively. Use the existing 3, 12 and 36 step
horizons and masking rules; no profile-specific split or masking implementation
is introduced.

## Verification boundary

Tests must exercise the public API against canonical member bytes supplied by
the test harness from the separately retained audit receipt. Do not commit or copy the 11.9 MB source member into the package or Git.
Independent literal oracles check row selection, channel mapping, split
boundaries, first eligible gap starts and the complete parsed indoor channel
sequence. The channel digest oracle serializes each row as uint32 little-endian
step, then nine temperature and nine humidity cells; room-six slots use byte
`00`, other cells use byte `01` followed by little-endian IEEE-754 binary64.
Its preregistered SHA-256 is
`b7110edc8acdd52053a3a30a2fffed0824b4cd3033494036c4d3f63a4a931c89`.
Positive controls show the existing synthetic task API and small fixture CSV
parser retain their behavior. A private bounded CSV-text helper is exercised
with small owned rows for timestamp grammar and ordering, non-finite values in
used and unused columns, exact row width, header order and room-six channel
mapping; it introduces no public file or text loading path. Negative controls
alter an unused suffix byte and truncate the member, and establish identity
rejection before parse; an oversized input is rejected before hashing. Source identity
checks do not claim archive verification, source authenticity beyond the
pinned digest, rights clearance for derived weather, downstream model quality,
field readiness, or release authorization.
