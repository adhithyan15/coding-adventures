# dsp-wavelets

`dspwavelets` is a standalone, zero-dependency Go 1.26 implementation of 1-D and
2-D Discrete Wavelet Transforms (DWT / IDWT), Continuous Wavelet Transforms
(CWT), and coefficient thresholding, maintaining behavioral parity with
`code/packages/rust/dsp-wavelets` and the normative contract in
[DSP06-wavelets.md](../../../specs/DSP06-wavelets.md) and
[dsp-wavelets.warrant](./dsp-wavelets.warrant).

## Features

- **Orthogonal wavelet families**: Haar, Daubechies (`Db2`, `Db4`, `Db6`, `Db8`),
  Symlets (`Sym4`), and Coiflets (`Coif1`) via tabulated analysis lowpass
  filters and QMF-derived highpass filters.
- **1-D DWT / IDWT (`DWT1D`, `IDWT1D`)**: Iterative Mallat pyramid
  decomposition and Smith-Barnwell synthesis with `Zero`, `Replicate`,
  `Reflect`, `Symmetric`, and `Periodic` boundary modes, plus `SplitLevels`
  and `SliceLevel` band-unpacking helpers.
- **2-D DWT / IDWT (`DWT2D`, `IDWT2D`)**: Separable row-then-column 2-D
  Mallat decomposition and synthesis in flattened `[LL_J | HL_J | LH_J | HH_J | ...]`
  layout.
- **Continuous Wavelet Transform (`CWT`)**: `Morlet` (`omega_0 = 6.0`) and
  `MexicanHat` (Ricker) scaleograms evaluated iteratively without recursion.
- **Thresholding**: `HardThreshold` and `SoftThreshold` helpers for wavelet
  denoising.
- **Zero-CVE invariants**: Explicit typed `errors.Is`-compatible errors,
  upfront `MaxSamples` (`1 << 24`), `MaxWaveletLevels` (`31`), and `MaxScales`
  (`1024`) capacity caps, checked arithmetic before allocation, non-finite
  rejection, FTZ denormal flushing (`1e-30`, `-0.0 -> +0.0`), and strictly
  iterative execution.

## Example

```go
package main

import (
	dspwavelets "github.com/adhithyan15/coding-adventures/code/packages/go/dsp-wavelets"
)

func roundTrip() ([]float32, error) {
	signal := make([]float32, 32)
	for i := range signal {
		signal[i] = float32(i) * 0.1
	}
	coeffs, err := dspwavelets.DWT1D(signal, dspwavelets.Haar(), 3, dspwavelets.BoundarySymmetric)
	if err != nil {
		return nil, err
	}
	return dspwavelets.IDWT1D(coeffs, dspwavelets.Haar(), 3, dspwavelets.BoundarySymmetric, uint32(len(signal)))
}
```

## Verification

```bash
go vet ./...
go test -race -count=1 ./...
go test -count=1 -cover ./...
```
