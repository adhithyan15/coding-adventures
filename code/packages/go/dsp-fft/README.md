# dsp-fft

Pure-Go, zero-dependency Fast Fourier Transform (FFT / IFFT) and real-input
spectrum (RFFT / IRFFT) package for the DSP01 layer. Operates on `float32`
signals and DSP00 interleaved `[re, im, re, im, ...]` complex buffers with
IEEE 754 little-endian byte entry points matching `dsp-fft.warrant`.

## Features

- **Radix-2 Cooley-Tukey (`FFTScalar`, `IFFTScalar`)**: strictly iterative
  decimation-in-time transform for power-of-two `N >= 1`.
- **Bluestein chirp-z (`BluesteinScalar`)**: arbitrary-length `O(N log N)` DFT
  for any `N >= 1` via length-`nextPow2(2N - 1)` linear convolution with
  `k^2 mod 2N` modular phase reduction.
- **High-level dispatch (`FFT`, `IFFT`, `RFFT`, `IRFFT`)**: routes
  power-of-two lengths to radix-2 and non-power-of-two lengths to Bluestein,
  returning a defensive `ComplexTensor` (`Real`, `Imag`, `Magnitude`, `Phase`,
  `Conjugate`).
- **Normalization & windowing**: `NormBackward` (default), `NormForward`, and
  `NormOrtho` modes via `*WithNorm`, plus `GenerateWindow` / `ApplyWindow`
  (`WindowRectangular`, `WindowHann`, `WindowHamming`, `WindowBlackman`).
- **Warrant byte operations (`FFTBytes`, `IFFTBytes`, `RFFTBytes`,
  `IRFFTBytes`)**: enforce every `dsp-fft.warrant` bound and error code.

## Quick start

```go
package main

import (
    dspfft "github.com/adhithyan15/coding-adventures/code/packages/go/dsp-fft"
)

func roundTrip() ([]float32, error) {
    realSig := []float32{1, 0, 0, 0, 2, -1, 0.5, 0.25}
    spec, err := dspfft.FFT(realSig, false)
    if err != nil {
        return nil, err
    }
    recovered, err := dspfft.IFFT(spec)
    if err != nil {
        return nil, err
    }
    return recovered.Real(), nil
}
```

## Safety and bounds

- Zero external dependencies, zero `unsafe`, zero `regexp`, zero ambient I/O.
- Upfront CWE-400 capacity caps (`MaxFFTLen = 1 << 20`, `MaxSamples = 1 << 24`)
  and overflow-checked slice allocations (CWE-190).
- Rejects `NaN` / `Inf` inputs and computation overflows; flushes output
  denormals below `1e-30` (FTZ) and canonicalizes `-0.0` to `+0.0`.
- Strictly iterative bit-reversal and butterfly loops (CWE-674 / CWE-835).

## Verification

```sh
go vet ./...
go test -race -count=1 ./...
go test -count=1 -cover ./...
```
