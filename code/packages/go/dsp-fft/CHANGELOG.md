# Changelog

## 0.1.0 — Go leaf dsp-fft module

- Implement standalone Go 1.26 leaf module `go/dsp-fft` with zero external
  dependencies and zero host capabilities (`required_capabilities.json`).
- Add `ComplexTensor` interleaved complex helper (`Real`, `Imag`, `Magnitude`,
  `Phase`, `Conjugate`, `MatrixShape`) with defensive copying and finiteness
  validation.
- Implement iterative radix-2 Cooley-Tukey FFT/IFFT, Bluestein arbitrary-N FFT,
  real-input `RFFT`/`IRFFT`, normalization modes (`NormBackward`,
  `NormForward`, `NormOrtho`), and taper windows (`WindowRectangular`,
  `WindowHann`, `WindowHamming`, `WindowBlackman`).
- Add `dsp-fft.warrant` byte-identical copy and `FFTBytes`/`IFFTBytes`/
  `RFFTBytes`/`IRFFTBytes` warrant operations enforcing all CWE-190/400/674
  bounds, `1e-30` FTZ denormal flushing, and `-0.0 -> +0.0` canonicalization.
- Add comprehensive unit, warrant contract, hostile-input, SplitMix64 PBT, and
  concurrent goroutine race tests.
