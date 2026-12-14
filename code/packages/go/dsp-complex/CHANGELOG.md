# Changelog

All notable changes to the Go `dsp-complex` package will be documented in this file.

## 0.1.0 — Go 1.26 scalar ComplexTensor

- Implement `ComplexTensor` with interleaved `[re, im, ...]` `float32` storage,
  defensive slice copying, and truncated `String()` formatting.
- Implement fallible, panic-free constructors `FromReal`, `TryFromReal`,
  `FromRealImag`, `FromInterleaved`, and `FromInterleavedBytes` with `MaxSamples`
  (`1 << 24`) caps (CWE-400), checked capacity arithmetic (CWE-190), and
  fail-closed `NaN`/`±Inf` rejection (CWE-20).
- Implement spectral projections and operators `Real`, `Imag`, `Magnitude`
  (overflow-safe `math.Hypot` + `MaxFloat32` clamp + `1e-30` FTZ), `Phase`
  (`math.Atan2` + `1e-30` FTZ), `Conjugate` (`-0.0 -> +0.0`), `MatrixShape`, and
  `MatrixDType`.
- Implement `dsp-complex.warrant` `Bytes`-level operations `FromRealBytes`,
  `FromRealImagBytes`, and `ConjugateBytes`.
- Provide `errors.Is`-compatible `*ComplexError` (`ErrInvalidInput`,
  `ErrLengthMismatch`, `ErrOddInterleavedLength`).
- Add unit tests, `dsp-complex.warrant` contract tests, hostile-input tests,
  deterministic SplitMix64 PBT tests, and concurrent goroutine race tests.
