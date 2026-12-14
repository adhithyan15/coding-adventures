# Changelog

## 0.1.0 — Standalone Go 1.26 dsp-conv module

- Implement DSP04 same-size 1-D (`Conv1D`), 2-D (`Conv2D`), and separable 2-D
  (`SepConv2D`) convolution with `BoundaryZero`, `BoundaryReplicate`,
  `BoundaryReflect`, and `BoundaryWrap`.
- Implement panic-free image filter design helpers (`GaussianBlurKernel`,
  `BoxBlurKernel`, `SobelXKernel`, `SobelYKernel`, `LaplacianKernel`,
  `SharpenKernel`).
- Implement `dsp-conv.warrant` IEEE-754 little-endian byte entry points
  (`Conv1DBytes`, `Conv2DBytes`, `SepConv2DBytes`) and include the byte-identical
  `dsp-conv.warrant` contract.
- Enforce upfront CWE-190 checked arithmetic, CWE-400 capacity caps, finite
  validation, `1e-30` FTZ / `-0.0` canonicalization, and strictly iterative loops.
- Add unit tests, warrant contract tests, hostile-input tests, SplitMix64 PBT
  tests, and concurrent race tests.
