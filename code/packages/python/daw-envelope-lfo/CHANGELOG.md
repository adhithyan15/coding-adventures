# Changelog

All notable changes to `coding-adventures-daw-envelope-lfo` will be documented in this file.

## [Unreleased]

### Changed

- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## [0.1.0] - 2026-11-29

### Added
- Pure Python parity port of `DAW01` (`daw-envelope-lfo`).
- `DahdsrEnvelope` with `Delay`/`Attack`/`Hold`/`Decay`/`Sustain`/`Release`, curve shaping (`Linear`, `Exponential`, `Logarithmic`), and `Retrigger`/`Legato`/`Steal` trigger modes.
- `MsegEnvelope` supporting up to 32 monotonic breakpoints, sustain point, and loop range.
- `LfoEngine` with 6 waveforms including deterministic `SplitMix64` `SampleAndHold` and tempo-sync beat divisions.
- `OnePoleSmoother` and `LinearRampSmoother` with FTZ (`1.0e-30`) and `-0.0` canonicalization.
- `ModulationMatrix` with iterative Kahn cycle detection (`MAX_MOD_NODES = 128`, `MAX_MOD_ROUTES = 128`).
- `daw-envelope-lfo.warrant`, `required_capabilities.json` (`[]`), hostile-input tests, and SplitMix64 PBT suite.
