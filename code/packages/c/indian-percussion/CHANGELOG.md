# Changelog

All notable changes to this package will be documented in this file.

## [0.1.1] - 2026-12-15

### Changed

- Added passive 1-pole low-pass noise filtering (`noise_lp_state`, `noise_lp_alpha`, `strike_exc_set_noise_cutoff_hz`) inside `ind_strike_exc_t` (`2200 Hz` default / *Dayan* finger pad, `700 Hz` *Bayan* palm thump) to eliminate harsh white-noise transient hiss while remaining strictly passive, FTZ-flushed, and zero-`<math.h>`.
- Tuned *Bayan* defaults (`fundamental_hz = 82.41` E2, `cavity_hz = 96.0`, `cavity_coupling = 0.55`, `heel_pressure = 0.25`, `damping = 0.18`), `BAYAN_MODE_SPECS`, `Ge`/`Ghe` excitation (`8.0/8.8 ms` pulse, `-110 -> +170` cents over `140 ms`), and `0.92` output scale, removing double-counted `heel_pressure` in `bayan_process_sample_internal`.
- Tuned *Dayan* `DAYAN_MODE_SPECS`, `Na`/`Ta`/`Tin`/`Tun` stroke weights and softer finger-pad excitation, natural membrane-tension pitch-drop (`+35 -> 0` cents over `18 ms` on `Na`/`Ta`/`Tin` preserving `stroke_decay_scale`), and `0.72` output scale.
- Balanced `ind_tabla_default_config` mix (`dayan_level = 0.72`, `bayan_level = 1.25`).
- Added `test_acoustic_spectral_warmth_and_parity` verifying Goertzel low-band dominance on `Tabla` `Dha` and `Bayan` `Ge`, warm 1st–3rd harmonic balance on `Dayan` `Na`, and exact cross-language parity vectors (`< 1e-6` for `Dha`, `Dhin`, `Ge`, `Na`).

## [0.1.0] - 2026-11-29

### Added

- Self-contained pure ISO C17 (zero `<math.h>` / `-lm`) implementation of `indian-percussion` (`IND04`).
- Passive coupled-form `ind_modal_resonator_t`, `ind_modal_bank_t`, `ind_helmholtz_cavity_t`, and `ind_splitmix64_t` strike synthesis.
- Synthesizers for `Tabla` (`Dayan`, `Bayan`, compound strokes), `Mridangam`, `Pakhawaj`, `Ghatam`, `Kanjira`, and `Dholak`.
- Bounded iterative zero-regex `ind_parse_bols` parser (`MAX_GROUP_DEPTH = 4`) and tempo-locked `ind_tala_renderer_t`.
- Zero-CVE & Family-1 hardening: pre-flight pointer/enum/bounds/overlap validation, checked arithmetic, volatile zero-on-free (`volatile unsigned char *`) destructors, `memset`-initialized configs with padding-free equality, and exact-size `malloc` boundary + SplitMix64 PBT test suites.
