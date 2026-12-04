# Changelog

All notable changes to the `indian-plucked-drone` crate will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial pure, `#![forbid(unsafe_code)]`, zero-dependency implementation of `IND02`.
- Implemented passive curved *jawari* bridge nonlinearity (`JawariBridge`) with orthogonal envelope-driven dispersion and *jiva* cotton-thread grazing buzz (`|R_jawari| <= 1.0`).
- Implemented continuous fractional-delay digital waveguide (`PluckedString`) supporting click-free *meend* bends up to `+700` cents without fret-step artifacts.
- Implemented sympathetic *taraf* string bank (`TarafBank`, `MAX_TARAF_STRINGS = 16`) coupled passively via bridge admittance `|k| < 1.0`.
- Implemented `TanpuraSynth`, `SitarSynth`, `SarodSynth`, `VeenaSynth` (Rudra & Saraswati), `SantoorSynth`, and `ModalBodyResonator` (`MAX_MODES = 32`).
- Hardened against CWE-20, CWE-190, CWE-369, CWE-400, and CWE-1333 with hostile-input and SplitMix64 property-based test suites.
