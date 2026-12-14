# Changelog

## 0.1.0 — Go leaf dsp-dct module

- Implement standalone Go 1.26 leaf module `go/dsp-dct` with zero external
  dependencies and zero host capabilities (`required_capabilities.json`).
- Embed minimal iterative radix-2 and Bluestein complex FFT helpers so
  `go/dsp-dct` builds as a self-contained leaf module without local `replace`.
- Implement 1-D `DCT` and `IDCT` across Types I–IV (`DctTypeI`..`DctTypeIV`)
  and `DctNormNone`/`DctNormOrtho`, plus separable 2-D `DCT2D` and `IDCT2D`.
- Add `dsp-dct.warrant` byte-identical copy and `DCTBytes`/`IDCTBytes`/
  `DCT2DBytes`/`IDCT2DBytes` warrant operations enforcing all CWE-190/369/400/674
  bounds, `1e-30` FTZ denormal flushing, and `-0.0 -> +0.0` canonicalization.
- Add comprehensive unit, naive-oracle parity, warrant contract, hostile-input,
  SplitMix64 PBT, and concurrent goroutine race tests.
