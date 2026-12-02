# Changelog

## [Unreleased]

### Changed
- Port test suite from `pytest` / `pytest-cov` to zero-dependency `coding_adventures_test_bootstrap` TAP v14 runner (`tests/run_tests.py`).

## 0.3.1 - 2026-11-21

### Hardened
- VER15 CWE/CVE security hardening (MUS-W8-D):
  - **CWE-20 / CWE-190**: Added O(1) `_safe_repr` error formatting across numeric, note, seed, and instrument validation; caught `OverflowError` on `float(...)` (`10**400`, `Fraction(10**400, 3)`) and `VariationProfile` pitch-jitter exponentiation into `ValueError`; rejected subnormal sample rates (`not isfinite(1.0 / rate)`) and overflowing partial/jitter amplitude sums (`not isfinite(total)` / `amp_factor` / `p_factor`); added strict `str` checks on `InstrumentProfile` / `GMProgram` fields and full stage-field `isinstance` checks in `InstrumentNoteRender.__post_init__`.
  - **CWE-400**: Hardened `InstrumentProfile.harmonic_profile` against generators, infinite iterators, and lying `__len__` (`OverflowError` or `> MAX_PARTIALS`) before tuple materialization.
  - Added dedicated `tests/test_hostile_inputs.py` and `tests/test_pbt.py` (`coding_adventures_test_bootstrap.prng.SplitMix64`) and `-p no:platformdirs` in `pyproject.toml`.

## 0.3.0 - 2026-11-16

### Changed
- A non-finite phase (e.g. `frequency * time` overflowing to inf) now yields NaN instead of raising `OverflowError` from `math.floor`, matching the Rust and TypeScript lanes. Finite inputs are bit-identical (the shared music-machine golden is unchanged).

### Changed
- Partial phases are reduced to [0, 1) cycles before `sin` (`phase - floor(phase)`, exact), because `trig.sin` is NaN beyond 2^29 radians (PHY00a 3.4.1, 7); identical in Python, Rust and TypeScript. Last-bit change in long notes.

### Fixed
- `musical-instruments` Warrant document fixed: `| guard.` claims put on one line, invalid `total_samples` bound replaced by the existing claim, ops with `rejects` now return Result. Document only. Note: the `instrument_signal_sample` bound `steps <= 64 * partial_count + 128` became `64 * 64 + 128` (`partial_count` is not that operation's parameter); this loosens it to the worst case and is sound because `MAX_PARTIALS = 64`.

## 0.2.0

- Completed `MUS05` §5 and §7 deterministic humanization: wired seeded
  `VariationProfile` (`pitch_cents_jitter`, `amplitude_jitter`, `attack_jitter_ms`,
  `seed`, `harmonic_jitter`) into `InstrumentSignal` and `render_instrument_note`.
- Added pure-Python deterministic `SplitMix64` PRNG conforming to `VER05` §2.1
  and `TF01` §5.1, ensuring 100% reproducible variation with zero ambient OS entropy.
- Enforced strict VER15 / CWE-400 bounds across all synthesis and envelope routines:
  `MAX_PARTIALS = 64`, `MAX_NOTE_DURATION_SECONDS = 60.0`,
  `MAX_SAMPLE_RATE_HZ = 192_000.0`, and `MAX_SAMPLE_COUNT = 16_777_216`.
- Protected against float-to-int rounding `OverflowError` (CWE-190) via `_safe_round_sample`.
- Guaranteed CWE-674 stack exhaustion freedom via strictly iterative synthesis loops.
- Enforced zero `re` and zero `eval`/`exec` dependencies (CWE-1333, CWE-94).
- Added `musical_instruments.warrant` with `warrant-spec::all-operands-public`, bounded
  step/heap/depth, and determinism claims.
- Updated `required_capabilities.json` with pure computation justification (`capabilities: []`).
- Added extensive test suite including property-based testing with deterministic
  SplitMix64 PRNG, adversarial numeric boundary fuzzing, and static AST security audits
  achieving 100.0% statement coverage.

## 0.1.0

- Added naive instrument profile types from `MUS05`.
- Added additive synthesis with ADSR envelopes and release tails.
- Added beginner presets for sine, flute, clarinet, violin, piano, plucked
  string, brass, organ, mallet, synth lead, synth pad, and effects.
- Added a full 128-entry General-MIDI-style melodic program catalog that maps
  keyboard programs onto the current naive preset library.
- Added note rendering to floating samples and signed 16-bit mono PCM.
