# dsp-conv

`dspconv` implements DSP04 same-size 1-D, 2-D, and separable convolution plus
canonical image filter design helpers as a standalone leaf Go 1.26 module with
zero external dependencies.

The normative specifications are [DSP04](../../../specs/DSP04-convolution.md)
and [dsp-conv.warrant](dsp-conv.warrant).

## Features

- **1-D convolution (`Conv1D`)** — same-size convolution (`len(out) == len(signal)`)
  with kernel centre `len(kernel) / 2`.
- **2-D convolution (`Conv2D`)** — direct row-major `[H, W]` convolution.
- **Separable 2-D convolution (`SepConv2D`)** — row pass followed by column
  pass in `O(H * W * (KH + KW))` time.
- **Boundary modes (`BoundaryMode`)** — `BoundaryZero`, `BoundaryReplicate`,
  `BoundaryReflect`, and `BoundaryWrap`, matching `scipy.ndimage.convolve`.
- **Image filter design helpers** — `GaussianBlurKernel`, `BoxBlurKernel`,
  `SobelXKernel`, `SobelYKernel`, `LaplacianKernel`, and `SharpenKernel`.
- **Warrant byte-level entry points** — `Conv1DBytes`, `Conv2DBytes`, and
  `SepConv2DBytes` over little-endian IEEE-754 `float32` buffers.

## Example

```go
package main

import (
    dspconv "github.com/adhithyan15/coding-adventures/code/packages/go/dsp-conv"
)

func example() ([]float32, error) {
    signal := []float32{1, 2, 3, 4, 5}
    kernel := []float32{0.25, 0.5, 0.25}
    return dspconv.Conv1D(signal, kernel, dspconv.BoundaryZero)
}
```

## Safety and bounds

All inputs are validated upfront with explicit typed errors (`*ConvError`)
before allocation:

- `MaxSamples = 1 << 24` (16,777,216 `float32` samples / 64 MiB).
- `MaxKernelLen = 1 << 20` (1,048,576 `float32` taps / 4 MiB).
- Checked dimension arithmetic prevents integer overflow (CWE-190).
- Non-finite inputs (`NaN`, `+/-Inf`) and non-finite intermediate sums are rejected.
- Outputs flush subnormals/near-zero values (`|x| < 1e-30`) to `+0.0` and
  canonicalize `-0.0` to `+0.0`.
- Execution is strictly iterative (no recursion) and uses zero `unsafe`,
  reflection, or host OS calls.

## Verification

```sh
go vet ./...
go test -race -count=1 ./...
go test -count=1 -cover ./...
```
