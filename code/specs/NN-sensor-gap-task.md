# NN — bounded office sensor-gap task

## Purpose and boundary

Define a reproducible CPU-sized benchmark input and synthetic fixture for
estimating missing office temperature in dashboard summaries. An estimate is
not a measurement, and this task has no heating or safety-control role. This
issue defines data and leakage boundaries; it does not train or publish a
model, establish real-building quality, or make a novelty claim.

The first deliverable uses only newly owned synthetic data and caller-supplied
CSV fixture text. Real UCI Appliances Energy Prediction data (dataset 374) is
`REAL_NOT_INGESTED`. Its UCI page states CC BY 4.0, while the API omits the
license. Dataset DOI: 10.24432/C5VC8G; cited article DOI:
10.1016/j.enbuild.2017.01.083. These identities do not pin the original
archive or CSV bytes or audit included notices. Any later ingestion must pin
those exact hashes, retain attribution and license notices, and validate
rights before reading the data. The dataset describes one house and is not
multi-building or sensor-failure evidence. Airport-weather-derived or
interpolated fields are excluded pending separate rights and leakage review.

## Versioned task contract

The bounded manifest is versioned and fixes the target `T4` in degrees
Celsius; `RH_4` in percent is a colocated hidden channel. One step is ten
minutes. The only permitted model inputs are explicitly listed indoor
temperature and relative-humidity channels among `T1`–`T9` and `RH_1`–`RH_9`,
excluding `T4` and `RH_4` during a gap, plus the last observed `T4` preceding
that gap and elapsed steps since that observation. The manifest must name the
selected channel subset and units. Do not use timestamps, weather, appliance
power, future endpoints, values inside a masked interval, or simulator-only
factors as model features. Gap duration is evaluation metadata; it is not a
future-known input.

Partition each chronological series into 60% train, 20% validation and 20%
test groups before masking. Purge context rows so no lookback window crosses a
group boundary. Gap starts and context must remain inside one group. Generate
gaps of 3, 12 and 36 steps (30 minutes, 2 hours and 6 hours) independently
within each group. Every masked interval hides both `T4` and `RH_4`; no
endpoint after the interval may enter the input. Record group, gap length,
mask, and target values separately so target-removal checks can compare the
masked and unmasked views.

## Synthetic fixture

The deterministic generator models coupled rooms with bounded integer or
fixed-point recurrence. It includes room-to-room lag, cyclic outdoor forcing,
independent heat pulses, per-room offsets, bounded noise and missingness.
Parameters and seed are explicit and finite; deterministic output must be
byte-for-byte repeatable. Fixtures include ordinary neighbor availability,
absent-neighbor controls, and outages more likely at high temperatures.
Entire seeds and building-parameter combinations are held out across splits;
rows from a held-out combination cannot leak to training through context.

This deliberately small simulator tests task mechanics and known failure
controls. Its equations and generated observations are assumptions for
fixtures, not evidence about real buildings. Synthetic masks on real
measurements would not prove actual sensor failure or multi-building
generalization. This issue does not ingest real observations or compare
real-only, synthetic-only, and mixed training.

## Bounded input and parser behavior

All public operations are pure in-memory transformations: no filesystem,
network, clock, global RNG, or implicit host service. The package must state
and enforce finite maxima for rows, bytes, events, series length, and numeric
parameters before allocation or iteration. CSV text is supplied by the
caller and parsed with the repository `csv-parser`; this task validates its
own exact header, allowed columns, finite numeric values, units, and row
bounds. The shared parser fills short rows with empty strings and discards
extra fields. The task can reject short rows because their filled values are
visible, but cannot detect discarded extra fields from parsed output alone.
Document this limitation and do not claim exact row-width enforcement or
strict CSV conformance that the dependency does not provide.

The `sensor_gap_task` package exposes a small immutable API: `task_manifest()`
returns the versioned feature and split contract; `generate_fixture(config)`
returns deterministic rows and source identity; `split_chronologically(rows,
manifest)` returns purged group assignments; `mask_gap(rows, start, steps,
manifest)` returns separate model-input and evaluation-target views; and
`parse_fixture_csv(text, manifest)` validates caller-supplied parsed rows.
Configuration and result records are immutable typed values. No API accepts an
implicit seed or chooses hidden configuration internally.

## Verification contract

Small committed fixtures must pin generator version, parameters, seed,
expected bytes or digest, and schema identity. Independent oracles must check:

- deterministic generator output and coupled-room lag / independent pulse
  behavior from separately computed expectations;
- exact gap lengths, both-channel masking, no future endpoint visibility,
  and no target values in the model-input view;
- chronological 60/20/20 groups, purged contexts, and whole-seed/building
  parameter holdouts;
- target removal leaves features unchanged and produces the same output for
  alternate hidden targets;
- absent-neighbor and temperature-dependent-outage controls are represented;
- malformed schema, non-finite/out-of-range parameters, and all resource
  limits fail through documented errors.

Tests use the repository deterministic `test-bootstrap` facilities, including
SplitMix64 and its property runner. They must not patch imported modules or
global state. The manifest and package declare zero host capabilities. Report
only package-local capability and policy checks actually run; tool or platform
checks absent from the available gate must be named as gaps.

## References

- UCI Appliances Energy Prediction, dataset 374,
  https://archive.ics.uci.edu/dataset/374/appliances+energy+prediction
- Candanedo et al. (2017), DOI 10.1016/j.enbuild.2017.01.083
- BRITS, arXiv:1805.10572; GRIN, arXiv:2108.00298 (prior work, not novelty
  exclusions or quality evidence)
