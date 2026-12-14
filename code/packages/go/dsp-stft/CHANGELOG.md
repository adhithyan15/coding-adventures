# Changelog

## 0.1.0 — Standalone Go 1.26 dsp-stft module

- Implement DSP05 `Window`, `Stft`, `Istft`, `Spectrogram`, `LogSpectrogram`,
  `HzToMel`, `MelToHz`, `MelFilterbank`, `MelSpectrogram`, `Mfcc`, matrix views
  (`RealMatrix`, `ComplexMatrix`), and lowered graph execution
  (`BuildStftGraph`, `StftViaRuntime`).
- Embed self-contained iterative radix-2 Cooley-Tukey FFT/IFFT, Bluestein
  arbitrary-length FFT/IFFT, `rfft`/`irfft`, and Makhoul orthonormal DCT-II so
  the module has zero external dependencies.
- Implement `dsp-stft.warrant` IEEE-754 little-endian byte entry points
  (`StftBytes`, `IstftBytes`, `SpectrogramBytes`, `LogSpectrogramBytes`) and
  include the byte-identical `dsp-stft.warrant` contract.
- Enforce upfront CWE-190 checked arithmetic, CWE-400 capacity caps, finite
  validation, `1e-30` FTZ / `-0.0` canonicalization, and strictly iterative loops.
- Add unit tests, warrant contract tests, hostile-input tests, SplitMix64 PBT
  tests, and concurrent race tests.
