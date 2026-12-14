# dsp-stft

`dspstft` implements the DSP05 Short-Time Fourier Transform (STFT) stack as a
standalone leaf Go 1.26 module with zero external dependencies (embedding
iterative radix-2 / Bluestein FFT and Makhoul DCT-II helpers internally).

The normative specifications are [DSP05](../../../specs/DSP05-stft.md) and
[dsp-stft.warrant](dsp-stft.warrant).

## Features

- **Window functions (`Window`, `WindowType`)** — `WindowRectangular`,
  `WindowHamming`, `WindowHann`, `WindowBlackman` (symmetric `[0, nFFT-1]`).
- **Forward STFT (`Stft`)** — strict-mode framing (`1 + (N - nFFT) / hopLength`)
  producing row-major `[numFrames, nFFT/2+1, 2]` interleaved `[re, im]` spectra.
- **Inverse STFT (`Istft`)** — overlap-add reconstruction with COLA window-squared
  normalization.
- **Spectrograms (`Spectrogram`, `LogSpectrogram`)** — power `|STFT|^2` and
  log-power `ln(|STFT|^2 + 1e-10)`.
- **Mel & MFCC (`HzToMel`, `MelToHz`, `MelFilterbank`, `MelSpectrogram`, `Mfcc`)** —
  HTK mel scale, row-normalized triangular filterbanks, and orthonormal DCT-II
  cepstral coefficients.
- **Matrix & graph helpers (`RealMatrix`, `ComplexMatrix`, `BuildStftGraph`,
  `StftViaRuntime`)** — structured `[frames, bins]` matrix views and explicit
  op-graph STFT lowering for power-of-two `nFFT >= 2`.
- **Warrant byte-level entry points** — `StftBytes`, `IstftBytes`,
  `SpectrogramBytes`, `LogSpectrogramBytes` over IEEE-754 little-endian bytes.

## Safety and bounds

- `MaxFFTLen = 1 << 20` (1,048,576 bins).
- `MaxSamples = 1 << 24` (16,777,216 `float32` samples / 64 MiB).
- `MaxFrames = 1 << 20` (1,048,576 frames).
- Checked arithmetic before all allocations (CWE-190), upfront bounds (CWE-400),
  zero division-by-zero (CWE-369), strictly iterative FFT/DCT/STFT (CWE-674),
  and `1e-30` FTZ / `-0.0 -> +0.0` output sanitization.

## Verification

```sh
go vet ./...
go test -race -count=1 ./...
go test -count=1 -cover ./...
```
