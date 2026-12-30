# MX — Offscreen Vulkan F32 Mul

The [Vulkan compute adapter](MX-vulkan-i32-add.md) accepts an equal-shape
binary32 elementwise multiply through `F32MulPlan`. The admitted MatrixIR
graph has two distinct input declarations, one F32 `Mul`, and a separate
result. IDs 0 and 1 are the inputs in declaration order, and ID 2 is the
result. All three tensor-table entries have shape `[N]` with
1 ≤ N ≤ 65,536. The graph has no literals or additional operations.
Each input payload contains exactly `4 * N` little-endian bytes.

`F32MulExecutor` uses the same validated submission, wait, and owned
readback lifecycle as `I32AddExecutor`. Its injected `MulDriver` supplies
only the Mul preparation hook alongside the existing completion methods.
The `native-vulkan` feature supplies `NativeMulDevice`, constructed from
an explicit trusted Vulkan entry and device selection. It builds both
kernels on the same device and queue, with shared descriptor and pipeline
layouts. `NativeDevice::from_entry` continues to build the I32 Add kernel
alone.

The native device admits at most one command from preparation until
release, including direct driver calls and calls across the two operations.
Buffer limits and the host visibility dependency are identical for the two
kernels. A pending wait retains command ownership. A failed or incomplete
command yields no readback, and device loss retires the device. Pending
native commands drain or quarantine their resources under the existing
rules.

## Binary32 result

The Mul shader reads raw 32-bit words. Finite products round once to
nearest with ties to even, including normal/subnormal boundaries and
overflow. Underflow to zero and zero multiplication use the XOR of operand
signs. Infinity with a nonzero non-NaN operand produces signed infinity.
A NaN operand or zero times infinity yields the canonical quiet NaN word
`0x7fc00000`.

Each finite, nonzero operand contributes a significand of at most 24 bits
and a scale from −149 through 104. Two 12-bit digits per significand form
an exact product in two 32-bit words. The partial products occupy at most
24 bits, the middle sum occupies at most 25, and the packed high word
occupies at most 16. Normalization and rounding use guarded 32-bit shifts.
The subnormal branch rounds directly in units of 2^−149, so a rounded
carry can reach the minimum normal word. The normal branch renormalizes a
rounded carry before testing overflow. A right shift of at least 49 rounds
a 48-bit product to zero. The shader requires no floating-point types,
64-bit integers, or optional Vulkan arithmetic features.

## Conformance

Check invalid typed admission, malformed payloads, timeouts, uncertain
waits, short readbacks, and device-loss cleanup with injected drivers.
On a selected physical device, replay named signal and gain inputs and
compare the scaled signal by raw bits. Cover signed zero, subnormal and
normal halfway cases, overflow, infinity and canonical NaNs. An optional
external corpus replay checks the same production kernel across command
lengths including partial workgroups and the maximum admitted extent.
