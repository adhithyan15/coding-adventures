# dsp-dct

Pure-Go, zero-dependency 1-D and 2-D Discrete Cosine Transform (DCT-I through
DCT-IV) package for the DSP02 layer. Operates on `float32` signals and
row-major `[height, width]` images with IEEE 754 little-endian byte entry
points matching `dsp-dct.warrant`.

## Features

- **1-D DCT / IDCT (`DCT`, `IDCT`)**: supports all four classical types
  (`DctTypeI`, `DctTypeII`, `DctTypeIII`, `DctTypeIV`) in both `DctNormNone`
  and `DctNormOrtho` conventions, matching `scipy.fft.dct` / `scipy.fft.idct`.
- **O(N log N) FFT reductions**:
  - DCT-I via symmetric length-`2(N - 1)` real FFT (`N >= 2`).
  - DCT-II via Makhoul even/reversed-odd pre-shuffle (`N >= 1`).
  - DCT-III via inverse Makhoul complex sequence (`N >= 1`).
  - DCT-IV via length-`2N` odd-frequency FFT (`N >= 1`).
  Embedded iterative radix-2 and Bluestein FFT helpers keep `go/dsp-dct` a
  standalone leaf module.
- **2-D DCT / IDCT (`DCT2D`, `IDCT2D`)**: separable row-then-column transform
  for JPEG blocks, perceptual hashes, and arbitrary `[height, width]` images.
- **Warrant byte operations (`DCTBytes`, `IDCTBytes`, `DCT2DBytes`,
  `IDCT2DBytes`)**: enforce every `dsp-dct.warrant` bound and error code.

## Quick start

```go
package main

import (
    dspdct "github.com/adhithyan15/coding-adventures/code/packages/go/dsp-dct"
)

func roundTrip8x8(block []float32) ([]float32, error) {
    coeffs, err := dspdct.DCT2D(block, 8, 8, dspdct.DctTypeII, dspdct.DctNormOrtho)
    if err != nil {
        return nil, err
    }
    return dspdct.IDCT2D(coeffs, 8, 8, dspdct.DctTypeIII, dspdct.DctNormOrtho)
}
```

## Safety and bounds

- Zero external dependencies, zero `unsafe`, zero `regexp`, zero ambient I/O.
- Upfront CWE-400 capacity caps (`MaxDCTLen = 1 << 20`, `MaxSamples = 1 << 24`)
  and overflow-checked slice allocations (CWE-190).
- Rejects `NaN` / `Inf` inputs and computation overflows; flushes output
  denormals below `1e-30` (FTZ) and canonicalizes `-0.0` to `+0.0`.
- Strictly iterative FFT and DCT loops (CWE-674 / CWE-835).

## Verification

```sh
go vet ./...
go test -race -count=1 ./...
go test -count=1 -cover ./...
```
