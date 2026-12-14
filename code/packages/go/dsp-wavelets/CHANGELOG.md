# Changelog

## 0.1.0 — Standalone Go dsp-wavelets module

- Implement standalone Go 1.26 `dspwavelets` module with zero external
  dependencies and behavioral parity with `code/packages/rust/dsp-wavelets`
  and `code/specs/dsp-wavelets.warrant`.
- Add 1-D and 2-D Mallat DWT/IDWT (`DWT1D`, `IDWT1D`, `DWT2D`, `IDWT2D`),
  band helpers (`SplitLevels`, `SliceLevel`), CWT (`Morlet`, `MexicanHat`),
  and coefficient thresholding (`HardThreshold`, `SoftThreshold`).
- Enforce Zero-CVE hardening: typed errors, checked integer arithmetic,
  upfront `MaxSamples`/`MaxWaveletLevels`/`MaxScales` bounds, finite checks,
  FTZ `1e-30` / `-0.0 -> +0.0` canonicalization, and strictly iterative execution.
- Add unit tests, `.warrant` contract tests, hostile-input tests, deterministic
  SplitMix64 property-based tests, and concurrent goroutine race tests.
