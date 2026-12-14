# Changelog

## 0.1.0 — Standalone Go daw-mixer module

- Implement standalone Go 1.26 `dawmixer` module with zero external
  dependencies and behavioral parity with `code/packages/rust/daw-mixer`
  and `code/specs/daw-mixer.warrant`.
- Add `AudioBlock`, `ChannelStrip`, `AuxSend`, `SoloMode`, `StudioMixer`
  (`MixerEngine`), `Bus`, `AutomationLane`, `MeterDetector`, `SafetyLimiter`,
  and all `.warrant` validation/clamping/edge primitives.
- Enforce Zero-CVE hardening: typed `errors.Is`-compatible errors, checked
  integer arithmetic, upfront `Max*` capacity caps, finite checks, FTZ `1e-30`
  and `-0.0 -> +0.0` canonicalization, safe narrowing, and iterative Kahn
  topological sorting with atomic error paths.
- Add unit tests, `.warrant` example/claim tests, hostile-input tests,
  deterministic SplitMix64 PBT tests, and concurrent goroutine race tests.
