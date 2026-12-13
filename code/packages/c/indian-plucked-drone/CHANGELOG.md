# Changelog

All notable changes to the `c/indian-plucked-drone` package will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-11-29

### Added
- Initial pure ISO C17 (zero `<math.h>`, zero `-lm`) parity port of `IND02` (`indian-plucked-drone`).
- Implemented `ipd_jawari_t` (passive asymmetric curved bridge, DC-preserving orthogonal lattice allpass, *jiva* cotton thread), `ipd_plucked_string_t`, `ipd_taraf_bank_t`, `ipd_modal_body_t`, `ipd_tanpura_t`, `ipd_sitar_t`, `ipd_sarod_t`, `ipd_veena_t`, and `ipd_santoor_t`.
- Hardened against CWE-20, CWE-119/125/787, CWE-190/191, CWE-369, CWE-400, CWE-401/415/416, CWE-476, CWE-674, CWE-681, CWE-908, and CWE-1333 with volatile-zero destructors, checked arithmetic, FTZ (`1.0e-30`) + `-0.0` canonicalization, pointer overlap checks, and transactional `render_block` atomicity.
- Added comprehensive pure ISO C17 test suite covering unit invariants, hostile inputs, exact-size `malloc(1 * ...)` boundaries, and SplitMix64 property-based tests.
