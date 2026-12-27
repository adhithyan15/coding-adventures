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
minutes. Its ordered observed-neighbor feature list is exactly
`T1,T2,T3,T5,T7,T8,T9,RH_1,RH_2,RH_3,RH_5,RH_7,RH_8,RH_9`; `T6` and `RH_6`
are excluded because UCI identifies them as outdoor north-side channels. Each
temperature channel is in degrees Celsius and each humidity channel is in
percent. Each row also carries a preceding observed `T4` value and elapsed
steps since that observation. For gap start `s` and predicted step `t`, these
are `T4[s-1]` and `t-s+1`, respectively. The last observed target is
intentionally observable; no value at or after `s` is. An observed neighbor
at the current step may be used, but no future row or endpoint may be used.
Do not use timestamps, weather, appliance power, values inside a masked
interval, or simulator-only factors as model features. Gap duration is
evaluation metadata; it is not a future-known input.

The exact caller-fixture CSV header is
`series_id,step,T1,T2,T3,T4,T5,T6,T7,T8,T9,RH_1,RH_2,RH_3,RH_4,RH_5,RH_6,RH_7,RH_8,RH_9`.
`series_id` is a bounded nonempty ASCII identifier, `step` is a zero-based
integer, temperature cells are finite decimal Celsius values in [-50, 60],
and humidity cells are finite decimal percentages in [0, 100]. Empty channel
cells mean unavailable; identity cells cannot be empty. The manifest pins
this ordered header, units, feature order, gap set `[3,12,36]`, split mode,
purge rule, and version. An extra header column or reordered header is
rejected. Rows cannot be proven to have exact width after `csv-parser` has
filled missing cells or discarded extra values.

For one real or caller-supplied chronological series of `N` rows, assign
groups before masking: train ends at `floor(3N/5)`, validation ends at
`floor(4N/5)`, and test ends at `N`. Version 1 fixes `purge_steps=36`: valid
gap starts must be at least 36 rows after a group's first row, and the full
target interval must end before that group's end. Context and the whole gap
must stay in one group. For synthetic
data, generate one series per caller-supplied configuration and assign whole
series by deterministic sorted series identity in a 3/1/1
train/validation/test layout. Never split a synthetic series across groups.
Seeds and complete canonical building-parameter vectors must each be unique
across all five inputs, so held-out groups cannot share a seed or parameter
vector. A new label or row count cannot disguise a repeated parameter vector.
Purge context at group edges here too. Generate
gaps of 3, 12 and 36 steps (30 minutes, 2 hours and 6 hours) independently
within each group. Every masked interval hides both `T4` and `RH_4`; no
endpoint after the interval may enter any input. Record group, gap length,
fixed mask, and targets separately. With one fixed start and mask, the
3/12/36 examples share identical feature vectors for their common initial
three steps. `valid_gap_start_max` is group stop minus 3, the inclusive
maximum for the shortest horizon; `mask_gap` always checks the actual
duration against the half-open group stop.

## Synthetic fixture

The deterministic generator models nine coupled rooms with integer
fixed-point recurrence in milli-degrees Celsius and milli-percent RH. Each
one-series configuration has an explicit series id, seed, nine-value
temperature and humidity offset vectors, heat-pulse event list, noise
amplitude, and missingness controls.
Let `base[r] = 20000 + temp_offset[r]` and
`out(t) = 6000 - floor(12000 * abs((t mod 144) - 72) / 72)`. Initial room
state at step zero is `base[r] + pulse(r,0) + noise_temp(r,0)`. Thereafter,
room `r` uses its previous state and the next room `q=(r+1) mod 9`:
`temp[r,t] = base[r] + trunc0(3*(temp[r,t-1]-base[r])/4) +
trunc0((temp[q,t-1]-base[q])/8) + trunc0(out(t)/8) + pulse(r,t) +
noise_temp(r,t)`. `trunc0` rounds toward zero. Pulses apply over the
half-open step interval `[start,start+duration)`. RH is
`clamp(50000 + rh_offset[r] - trunc0((temp[r,t]-base[r])/2) +
noise_rh(r,t), 0, 100000)` milli-percent. SplitMix64 samples temperature then
humidity noise for each room in ascending room order at each step, using
`bounded(2*amplitude+1)-amplitude`; zero amplitude still follows the same
sampling order. Output is byte-for-byte repeatable.
Canonical building identity is the complete ordered physical/sensor parameter
vector: nine temperature offsets, nine humidity offsets, noise amplitude and
the fixed recurrence version. It excludes seed, series id, row count, pulse
events and outage/dropout schedules. A shared recurrence version identifies
the fixture equation only; it does not claim distinct real-building physics.
Fixtures include ordinary neighbor availability, explicit dropout events for
absent-neighbor controls, and an optional T4 outage threshold that marks T4
and RH4 unavailable when latent T4 reaches the threshold. Freeze the resulting
missingness flags before hidden-value perturbation. Missingness flags, latent
factors, seeds and parameter vectors are separate from model inputs. Whole
seeds and complete parameter vectors are held out across groups. Event steps
are scattered into bounded room/channel schedules in O(total event duration),
not by rescanning every event for every room and row. Valid per-event bounds
do not guarantee that overlapping pulses remain inside [-50, 60] C: if an
aggregate trajectory leaves the sensor's declared unit range, generation
rejects it at the row boundary. It does not clamp or widen the units.

This deliberately small simulator tests task mechanics and known failure
controls. Its equations and generated observations are assumptions for
fixtures, not evidence about real buildings. Synthetic masks on real
measurements would not prove actual sensor failure or multi-building
generalization. This issue does not ingest real observations or compare
real-only, synthetic-only, and mixed training.

## Bounded input and parser behavior

All public operations are pure in-memory transformations: no filesystem,
network, clock, global RNG, or implicit host service. Version 1 pins limits:
at most 10,000 parsed rows, 2,097,152 UTF-8 CSV bytes, 5 synthetic series,
2,000 rows per series, 100,000 pulse/dropout event records and 100,000 expanded
event-step applications across the five-series synthetic split, and at most
200,000 generated channel cells. A standalone one-series generation call has
the same record and application maxima. The last
bound counts 18 logical sensor channel values per row, regardless of the
separately retained synthetic truth and observed views. Five series × 2,000
rows × 18 channels = 180,000, which is below 200,000; the CSV row limit also
implies 10,000 × 18 = 180,000. It is a derived invariant, not a separate
runtime branch. Seed is an unsigned 64-bit integer. Each temperature
offset is in [-5,000, 5,000] milli-degrees; each humidity offset is in
[-10,000, 10,000] milli-percent; noise amplitude is in [0, 1,000]
milli-degrees; pulse magnitude is in [-10,000, 10,000] milli-degrees; pulse
duration is in [1, 36] steps; and optional outage threshold is in
[-50,000, 60,000] milli-degrees. Reject violations before materializing rows
or event expansions. Event `start_step` is in [0, 1999]; a duration may extend
beyond the configured series and is clipped at its row boundary. This finite
index domain also bounds canonical source-identity serialization. Parameter
vectors must have exactly nine values for each offset kind and event lists must
fit the event cap. A generated series has at most 36,000 missingness entries
(2,000 rows × 18 channels); validate that tuple bound before sorting or
serializing it. CSV text is supplied by the caller and parsed with the
repository `csv-parser`; reject a character count over 2,097,152 before UTF-8
encoding, then validate the encoded-byte bound and exact header. This task
validates its
own exact header, finite numeric values, units, required identity cells, and
row/byte bounds. The shared parser fills short rows with empty strings and
discards extra fields. Because empty channel cells are valid unavailable
values, those behaviors make exact row-width differences indistinguishable
after parsing. Do not claim exact row-width enforcement or strict CSV
conformance that the dependency does not provide.

The `sensor_gap_task` package exposes immutable typed records and functions.
`GeneratorConfig(series_id, seed, rows_per_series,
temperature_offsets_millicelsius, humidity_offsets_millipercent, pulses,
noise_millicelsius, dropout_events, t4_outage_threshold_millicelsius)` carries
explicit inputs for exactly one series; offset fields are nine-int tuples,
pulses and dropouts are immutable event tuples, and the threshold is `int | None`.
`HeatPulse(room, start_step, duration_steps, magnitude_millicelsius)` and
`DropoutEvent(channel, start_step, duration_steps)` are the event records.
`SensorRow(series_id, step, temperatures_c, humidities_percent)` carries nine
optional finite numeric values for each channel family. `Fixture(rows,
truth_rows, source_id, generator_version, series_id, seed, building_parameters,
parameters, missingness)` keeps observed rows, latent truths and identity
separate. `TaskManifest(version,
header, units, feature_names, gap_steps, split_mode, purge_steps, limits)`
carries the frozen contract. `SplitAssignment(series_id, group, first_step,
stop_step, valid_gap_start_min, valid_gap_start_max)` describes half-open
groups and eligible starts. `ModelFeatures(neighbors, preceding_t4_c,
elapsed_steps)`
contains 14 ordered neighbor values plus the two observable context fields.
`MaskedExample(features, targets, label_available, masked_channels, split,
gap_steps)` keeps T4 labels separate from features; RH_4 is hidden but is not a
prediction label. The functions are `task_manifest()`,
`generate_fixture(config)`, `split_chronologically(rows, manifest)`,
`split_synthetic_fixtures(fixtures, manifest)`,
`mask_gap(rows, start, steps, manifest, split, fixture=None)`, and
`parse_fixture_csv(text, manifest)`. No API accepts an implicit seed or
chooses hidden configuration internally. `split_chronologically` partitions
one caller-provided series by row index. `split_synthetic_fixtures` accepts
exactly five `Fixture` records, validates distinct seeds and canonical
building vectors, sorts series ids, and returns three train, one validation
and one test assignment. No generator API silently creates held-out
configurations.
`mask_gap` requires the explicit immutable `SplitAssignment` for the series.
Every input row must carry the assignment's series id. It rejects a start
before `first_step + 36` and any interval whose full target crosses the
half-open group stop; `start + steps <= stop_step` is required. It does not
infer synthetic group membership from a row label.

`source_id` is a deterministic content identity, not an authentication token.
Before synthetic fixtures enter a split, the splitter validates all canonical
generator parameter values and caps, reconstructs each one-series config,
reruns the deterministic generator within the task-wide event budget, and
compares the full observed and truth views, missingness, parameter vectors and
source identity. This establishes consistency with the claimed simulator
configuration; it does not attest to real data, physical-building identity or
external provenance. `mask_gap` may use synthetic labels only when passed the
validated `Fixture` whose observed rows exactly match the row argument. Caller
CSV has no synthetic truth escape hatch.

`Fixture.rows` contains the observed view, where missing sensor cells
are `None`; `Fixture.truth_rows` contains the generator's complete latent
values and remains separate from every feature view. `mask_gap` accepts an
optional validated `Fixture` only for newly generated synthetic labels.
Without that explicit fixture, evaluation labels come only from supplied observed
rows. A missing real target stays `None` with `label_available=False` and is
unscorable; no value is imputed or fabricated as ground truth. Feature records
are built from observed rows only. `MaskedExample.targets` contains the T4
labels, `label_available` carries one boolean per step, and RH_4 is masked as
a feature but is not a prediction label.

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

Independent expected-value oracles must cover the generator's zero-noise
case, a manually calculated one-step coupled-room lag, independent pulse
locality, whole-series/parameter/seed split assignments, and exact 3/12/36
mask and shared-prefix expectations. Target-removal invariance applies only
to masked `T4` and `RH_4`; changing pre-gap `T4` is expected to change
features. Positive controls must show that changing an available current-step
neighbor or preceding `T4` changes features, while changing masked target
values and future endpoints does not. Compare model inputs separately from
labels; labels must track their own target changes. Keep the mask fixed before
perturbing temperature-dependent outage targets.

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

## Build portability

The Python package build has a dedicated Windows front. It creates a Python
3.12 virtual environment, installs its own pytest, coverage and Ruff tools, and
runs the same 95% branch-coverage test suite and Ruff checks as the Linux
BUILD. The Windows recipe sets a semicolon-separated relative PYTHONPATH for
this package, csv-parser, and test-bootstrap using cmd.exe syntax and the
venv's Scripts\\python.exe. Windows execution must be verified by a successful exact-head hosted Windows build;
the repaired recipes are currently unexecuted/pending.
