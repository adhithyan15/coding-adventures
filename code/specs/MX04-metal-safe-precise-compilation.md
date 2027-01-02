# MX04 extension — Explicit safe/precise Metal shader compilation

`metal-compute` offers an Apple-only
`MetalDevice::compile_safe_precise(source)` alongside its existing
`compile(source)`. It operates on the Metal device the caller already holds.
The caller controls which shaders use the selected compiler settings.
Ordinary compile continues passing nil options to the same compiler entry;
MX04 backend profiles, MatrixIR, ComputeIR and executor packets retain their
existing meaning.

The selected entry creates one owned `MTLCompileOptions` per build. It
requires the setters and getters for both `mathMode` and
`mathFloatingPointFunctions` before setting either field. It requests
`MTLMathModeSafe` (0) and `MTLMathFloatingPointFunctionsPrecise` (1), then
reads back both values before submitting the shader. These are the compiler
settings introduced in macOS 15 and iOS 18. Runtime selector availability
and actual readback govern admission. An unavailable options object yields
`SafePreciseCompileError::OptionsUnavailable`, an absent accessor yields
`MissingSelector`, and a readback mismatch yields `RejectedSetting`. The
latter records the getter and returned value. The driver is called only
with the verified options object, and shader-compilation failures retain the
ordinary `MetalError` diagnostic in `Compiler`.

This option selects compiler behavior. Shader authors still define the
operation sequence and use explicit contraction control where separate
rounding matters. Explicit fused intrinsics stay fused under this option.
The qualification uses exact ordered F32 operations with an observed
fusion-sensitive result, an order-sensitive accumulation and signed zero.
The API does not establish universal cross-device bitwise equivalence for
arbitrary shader source. Rounding checks are limited to the tested profile.
Device-specific subnormal flushing remains possible with these settings.

This crate's existing non-Apple device stub retains its existing interface.
There is no alternate compiler invocation if strict options cannot be
established. The API adds neither a default safe profile nor a per-executor
setting, and changes neither command submission nor terminal settlement.

## Qualification

Inject an options object and a compiler callback to inspect selector order,
the exact assigned values, readback, failure branches and the single
compiler call. Refuse absent object, each absent selector and each incorrect
readback before compiler entry. Propagate a driver failure without another
compile attempt. On Metal, compile and execute the exact contraction,
accumulation order and signed zero controls; include deliberate fused and
reordered arithmetic to distinguish mistakes in the control. Confirm that
ordinary compile remains a separate working entry.
