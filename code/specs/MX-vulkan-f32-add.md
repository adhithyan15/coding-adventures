# MX — Offscreen Vulkan F32 Add

The [Vulkan compute adapter](MX-vulkan-i32-add.md) admits a graph with
one binary32 elementwise Add through `F32AddPlan`. The graph declares
two distinct F32 vector inputs in positions 0 and 1, one Add using
them, and a separate F32 result with ID 2. All three declarations use
the same shape `[N]` with 1 ≤ N ≤ 65,536. It contains no literals or
additional operators. Payloads follow declaration order and contain
exactly `4 * N` little-endian bytes per input.

`F32AddExecutor` uses the existing command ownership and completion
path through the typed `F32AddDriver` preparation hook. The
`NativeF32AddDevice` constructor takes an explicit trusted Vulkan entry
and physical device and queue selection. It compiles the fixed I32 Add,
F32 Mul, and F32 Add pipelines on one device. Their descriptor and
pipeline layouts, queue, buffer limits, and single command slot are
shared. The earlier native constructors keep their existing kernel sets.

Each native command retains its slot from preparation until release,
including direct driver calls across the three operations. Wait, retry,
readback, driver retirement, and pending resource quarantine follow the
existing [Vulkan command ownership rules](MX-vulkan-i32-add.md).

## Exact binary32 addition

The shader uses only unsigned 32-bit arithmetic and raw words. It
returns exact addition rounded to nearest, ties to even, with gradual
underflow and signed infinities. NaN inputs and opposite infinities yield
the canonical quiet NaN `0x7fc00000`. An exact cancellation returns
positive zero. A pair of negative zeros returns negative zero; addition
of zero to a nonzero finite value preserves the nonzero value.

Order finite magnitudes before alignment. Treat subnormals as having
effective exponent field 1 without a hidden bit. Append three bits to
both significands. Align the smaller extended significand by shifting
right and setting its last bit if any discarded bits are nonzero. For
an exponent distance of at least 32, a nonzero value aligns to 1.
The extended magnitudes fit 27 bits, their sum fits 28 bits, and the
ordered difference is nonnegative.

Alignment is exact at distances through 3. When information was
discarded, the jammed result is odd and less than one extended unit from
the exact result. A difference with discarded alignment needs at most
one left normalization. Consequently the approximation cannot cross an
even normalization or rounding boundary, including a halfway threshold
at the original scale after one left shift. Round by three bits for a
normal result or four for a carry at the original scale. Stop left
normalization at effective exponent 1. A rounded carry is renormalized
before overflow handling.

## Conformance

Verify typed rejection of other operations, malformed payloads, and
stage-specific submission and completion failures. On an explicitly
selected physical device, compare the named sum by raw binary32 words.
Check the same device's F32 Mul and I32 Add slot
ownership. An external corpus exercises dispatch boundaries and compares
the kernel against an exact dyadic oracle, with cases for halfway values,
alignment distances, subnormal cancellation, overflow, zeros, and NaNs.
