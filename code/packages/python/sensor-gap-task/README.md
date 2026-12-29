# coding-adventures-sensor-gap-task

A small, CPU-only task definition for reconstructing a missing office
temperature channel for dashboard estimates. Results are estimates, never
measurements, and the task has no heating or safety-control role.

## Scope

Version 1 freezes a ten-minute task around T4 in Celsius. The only observed
neighbor inputs are the ordered indoor channels T1, T2, T3, T5, T7, T8, T9,
RH_1, RH_2, RH_3, RH_5, RH_7, RH_8 and RH_9. T4 and RH_4 are hidden during a
gap. T6 and RH_6 are excluded because UCI identifies those as outdoor
north-side channels. Each sample uses observed neighbors at that same step,
the last observed T4 before the gap and elapsed steps since that reading.
Future endpoints, timestamps, weather, appliance power and simulator-only
fields are not model inputs. Gap duration is evaluation metadata.

The task supports 3, 12 and 36 step gaps (30 minutes, 2 hours and 6 hours).
Groups are fixed before masking: a single chronological series uses 60/20/20
row groups with a 36-step context purge; synthetic data uses five explicitly
supplied whole series, with three train, one validation and one test. Synthetic
series must have distinct seeds and distinct complete building parameter
vectors. No hidden series, seed or building configuration is chosen for the
caller.

The package includes a bounded loader for the first 8,640 indoor rows from the
canonical UCI Appliances Energy Prediction CSV member. The data itself is not
bundled. Its UCI page states CC BY 4.0; citation, member identity, provenance
and transformation notes travel in the returned profile. This package does not
train a model, establish real-building quality, or publish weights.

## Quick start

```python
from sensor_gap_task import (
    GeneratorConfig,
    HeatPulse,
    generate_fixture,
    split_synthetic_fixtures,
    task_manifest,
)

manifest = task_manifest()
config = GeneratorConfig(
    series_id="building-a",
    seed=17,
    rows_per_series=120,
    temperature_offsets_millicelsius=(0,) * 9,
    humidity_offsets_millipercent=(0,) * 9,
    pulses=(HeatPulse(room=3, start_step=44, duration_steps=3,
                      magnitude_millicelsius=2_000),),
    noise_millicelsius=80,
    dropout_events=(),
    t4_outage_threshold_millicelsius=None,
)
fixture = generate_fixture(config)
print(fixture.source_id)       # deterministic source identity
print(fixture.rows[44])        # observed view; missing cells are None
print(fixture.truth_rows[44])  # synthetic truth, kept separate from features

other_fixtures = tuple(
    generate_fixture(GeneratorConfig(
        series_id=f"building-{index}",
        seed=17 + index,
        rows_per_series=120,
        temperature_offsets_millicelsius=(index * 100,) * 9,
        humidity_offsets_millipercent=(0,) * 9,
        pulses=(),
        noise_millicelsius=80,
        dropout_events=(),
        t4_outage_threshold_millicelsius=None,
    ))
    for index in range(1, 5)
)
fixtures = (fixture, *other_fixtures)
synthetic_assignments = split_synthetic_fixtures(fixtures, manifest)
```

`split_synthetic_fixtures` accepts exactly five caller-supplied `Fixture`
objects. It sorts their series ids, validates unique seeds and full building
vectors, and returns explicit immutable split assignments. For a caller-owned
CSV series, use `parse_fixture_csv(text, manifest)` and
`split_chronologically(rows, manifest)`.

To make a gap example, pass the explicit assignment returned by one of those
split functions:

```python
from sensor_gap_task import mask_gap

example = mask_gap(
    fixture.rows,
    start=60,
    steps=12,
    manifest=manifest,
    split=next(
        assignment for assignment in synthetic_assignments
        if assignment.series_id == fixture.series_id
    ),
    fixture=fixture,
)
print(example.features)        # observed inputs only
print(example.targets)         # separate T4 labels
print(example.label_available) # False for missing real labels without truth
```

`mask_gap` accepts an optional generated `fixture` for separately retained
synthetic truth. It replays the bounded simulator from the fixture's explicit
configuration and checks that the supplied observed rows match. Without a
fixture, a missing target stays `None` and is marked unscorable. RH_4 is masked
from input but is not a prediction label. Replay checks simulator consistency;
the content digest is not external provenance or authentication.
The immutable manifest rejects altered feature lists, horizons or limits.

## UCI 374 indoor profile

The source is UCI Appliances Energy Prediction, dataset 374, cited as
Candanedo (2017), DOI 10.24432/C5VC8G; article DOI
10.1016/j.enbuild.2017.01.083. Its UCI page states CC BY 4.0. The caller
passes the already-extracted canonical member bytes to the pure loader; the
package does not open archives, paths or network connections. It checks the
16 MiB input cap, exact member byte count and full-member SHA-256 before
decoding or parsing. The archive SHA-256 is retained as provenance only.
The loader validates timestamps and all finite numeric cells across all 19,735
source rows, but constructs sensor rows only for the first 8,640 in order. The
profile preserves nominal ten-minute steps and exact first and last timestamp
strings. The source timezone is recorded as
`UNKNOWN`. T6 and RH_6 are validated and omitted from the sensor channel slots;
weather, appliance, lights and date fields do not become model inputs. One
chronological split yields train `[0,5184)`, validation `[5184,6912)` and test
`[6912,8640)`, with 36-step purge starts 36, 5220 and 6948.

```python
from sensor_gap_task import load_uci374_indoor_v1

# The caller obtains these bytes through its own authorized data binding.
profile = load_uci374_indoor_v1(canonical_member_bytes)
print(profile.rows[0])
print(profile.assignments)
```

The profile describes one house over one source interval. It does not show
actual sensor failures, multi-building performance, model quality or weight
release rights.

## Bounds and CSV behavior

The existing fixture CSV parser caps text at 2 MiB and 10,000 rows. The UCI
member loader has its separate 16 MiB exact-member bound and returns at most
8,640 rows. A generated series is at
most 2,000 rows; pulse/dropout records and expanded event applications have
explicit limits. Eighteen channel values across five 2,000-row series total
180,000 logical channel cells, below the 200,000 cap. Truth and observed views
do not double-count logical sensor cells. Numeric inputs and simulator
parameters have finite bounds; event start steps are in `[0, 1999]`, and
durations clip at the series end. Overlapping pulses are summed, and generation
rejects a trajectory outside the declared sensor units without clamping. No
filesystem, network, clock, global RNG or process service is used.

CSV text is caller supplied and parsed by the repository `csv-parser`. The
task validates exact ordered headers, identifiers, steps and numeric ranges.
It checks character count before UTF-8 encoding, then enforces the 2 MiB byte
limit.
The shared parser fills short rows with empty strings and discards extra row
fields. Since empty sensor cells mean unavailable, the task cannot distinguish
those row-width cases after parsing and does not claim an exact row-width
check. The parser's permissive behavior is documented rather than reimplemented.

## Simulator assumptions

The deterministic integer recurrence models coupled-room lag, a 144-step
triangular outdoor cycle, independent room heat pulses, offsets, bounded
SplitMix64 noise and missingness. Temperature-dependent outage selection is
frozen before hidden-value perturbation. It is a fixture for testing task and
leakage mechanics, not a model of real-building truth or actual sensor failure.

## Development

The source directly depends on the repository `csv-parser` and
`test-bootstrap` packages using local first-party uv sources. Run the package
tests and lint through the repository build plan or with those package source
directories on `PYTHONPATH`.

## Build platforms

The Linux `BUILD` and Windows `BUILD_windows` create their own Python 3.12
virtual environments, install pytest, coverage and Ruff, and run the same
pytest suite with a 95% branch coverage threshold plus Ruff checks. The Windows
recipe uses `cmd.exe`, semicolon-separated relative source paths, and
`.venv\Scripts\python.exe`. Windows execution is only confirmed by the hosted
Windows build; a local metadata audit does not claim platform execution.
