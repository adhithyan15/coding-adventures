# Changelog

## 0.1.0

- Initial TypeScript (`Float64Array`) port of DAW06 (`daw-time-fx`).
- Implemented `TapeDelay`, `Chorus`, `ThroughZeroFlanger`, `Phaser`, `FdnReverb`, and `TimeFxError` subclass hierarchy.
- Hardened against CWE-20, CWE-190, CWE-369, CWE-400, CWE-674, CWE-681, CWE-1321, and CWE-1333 with transactional `processBlock` atomicity, planar `Float64Array` aliasing rejection, pre-FTZ bounds checks, and `safeFormatValue`.
- Added unit tests, hostile input tests, and `@coding-adventures/test-bootstrap` property-based & fuzz tests.
