# dsp-complex

`dspcomplex` is a standalone Go 1.26 leaf package implementing
`ComplexTensor`, the interleaved `[re, im, re, im, ...]` `float32` complex
signal container for the DSP layer (`DSP01` Phase 2 / `DSP00`).

## V1 Storage Layout

A length-`N` complex signal is stored as an interleaved `[]float32` of length
`2 * N`:

```text
[re_0, im_0, re_1, im_1, ..., re_{N-1}, im_{N-1}]
```

This matches the `[N, 2]` `F32` matrix-IR shape convention while remaining a
zero-dependency Go standard library package.

## Usage

```go
package main

import (
    dspcomplex "github.com/adhithyan15/coding-adventures/code/packages/go/dsp-complex"
)

func inspectSpectrum() (dspcomplex.ComplexTensor, error) {
    sig, err := dspcomplex.FromReal([]float32{1.0, 0.0, -1.0, 0.0})
    if err != nil {
        return dspcomplex.ComplexTensor{}, err
    }
    _ = sig.Magnitude() // [1.0, 0.0, 1.0, 0.0]
    _ = sig.Phase()     // [0.0, 0.0, pi, 0.0]
    return sig.Conjugate(), nil
}
```

## Security and Verification Invariants

- **Zero external dependencies**: Go standard library only.
- **Zero ambient authority**: empty `capabilities` in
  `required_capabilities.json`; no `os`, `net`, `io/fs`, `reflect`, `time`,
  `math/rand`, `crypto/rand`, `unsafe`, `regexp`, or `fmt.Print*`.
- **CWE-400 (Resource Exhaustion)**: capped at `MaxSamples = 1 << 24` complex
  elements (`MaxRealBytes = 67108864`, `MaxInterleavedBytes = 134217728`).
- **CWE-190 (Integer Overflow)**: checked capacity arithmetic before `make`.
- **Finite & FTZ DSP outputs**: rejects `NaN`/`±Inf` inputs fail-closed;
  overflow-safe `Magnitude` via `math.Hypot` clamped to `math.MaxFloat32`;
  denormal outputs (`|x| < 1e-30`) and `-0.0` flushed to `+0.0`.
- **No panics on hostile inputs**: all constructors (`FromReal`, `TryFromReal`,
  `FromRealImag`, `FromInterleaved`, `FromInterleavedBytes`) return typed
  `errors.Is`-compatible `*ComplexError` values.
- **Warrant contract**: `dsp-complex.warrant` is kept byte-identical to
  `code/specs/dsp-complex.warrant`.

## Verification

```sh
go vet ./...
go test -race -count=1 ./...
go test -count=1 -cover ./...
```
