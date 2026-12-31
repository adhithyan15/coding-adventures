# OpenCL F32 Add executor

`matrix-opencl` provides an opt-in executor for equal-shape F32
`Add` using the existing [MX02 placed graphs](MX02-compute-ir.md),
[MX03 requests](MX03-executor-protocol.md), and
[MX04 profiles](MX04-compute-runtime.md). The default attachment advertises
only F32 Add. The separate [Mul attachment](MX-opencl-f32-mul.md) adds
elementwise multiplication to a device with that capability. Existing CPU registration and execution do
not acquire an OpenCL driver. If this optional backend is unavailable
or a graph exceeds its admission bounds, the caller can select the
ordinary CPU path.

The runtime caller selects a physical GPU and owns the choice of
driver. The selected platform is passed explicitly to context creation.
The optional native implementation accepts an already opened,
trusted OpenCL library, a platform index, and a GPU index. It resolves
only the OpenCL 1.2 entry points needed here. GPU status, an available
compiler, little-endian storage, and binary32 round-to-nearest and
infinity/NaN support are prerequisites. Core executor tests may supply
an independent implementation of the narrow buffer and Add interface.

## Admission and placement

Each tensor referenced by a packet's input or output bindings, inline
constants, or binary operands and results must reside on the selected
OpenCL executor. It must be F32 with rank at most four, dimensions up to
65,535, and at most 16 MiB of declared bytes. The executor checks these
bounds before validating the packet's placed lifetimes and before any
driver work.

A packet from a mixed execution plan can retain unreferenced tensor table
entries for other executors or formats. The table includes those entries
in its 256-entry limit and still requires their IDs to match their slots.
The input, output and constant lists each have a 256-entry limit, and the
operation list has a 768-entry limit. Resident and newly staged
allocations together are bounded by 64 MiB and 256 buffers. A
zero-element Add requires no device dispatch.

The executor receives local inputs already uploaded by its caller.
Inline constants are copied to their declared local buffers.
Compute outputs use their declared allocated placements.
Output aliases retain their positional binding and can be downloaded
more than once. The caller handles cross-executor moves. Direct
dispatch on the default attachment supports local `Alloc`, `Free`, and F32 `Add`; other ops or
direct transfers are refused. Driver-dependent work starts after
graph geometry, operations, bindings and provisional allocation totals
have been checked.

Direct upload and download use checked extents. Graph outputs and
inline constants are staged as owned device buffers. Existing
caller-owned inputs are read-only during dispatch. Failed allocation,
upload, or compute drops staged buffers, preserves existing logical
allocations and publishes no output buffers. The native driver owns an event for every
queued clear, transfer, or Add, and only a successful event wait
allows publication. A failed wait makes the queue unavailable for
further computation while preserving release of owned buffers. A
successful dispatch publishes staged live buffers and commits deferred
frees. An unused buffer reservation from the selected-device runner may
be replaced by a staged literal or output. A failed resize preserves
the previous reservation size and contents. An uploaded or graph-bound
buffer is not an unused reservation.

## Binary32 semantics

Buffer payloads are little-endian F32. The fixed OpenCL kernel adds
once with round-to-nearest, ties-to-even. It uses integer bit transport
for subnormal values on devices that flush them. When both encoded
exponents are at most 25, lift both operands by 2^24 before adding.
This keeps finite nonzero inputs and any finite nonzero sum in the
normal range during the device operation. Restoring the exponent
produces a normal value or its exact subnormal bit pattern. The
larger-exponent path uses an ordinary OpenCL Add. Subnormal operands
are below half the smallest relevant rounding gap on that path.
Zero signs are preserved by the specified addition. NaN payload
identity is outside the contract.

The model artifact carries only the frozen graph, its literal bias
bytes, and the typed ordered names used by the caller. As with other
executors, a separate caller chooses the backend and supplies its data.
A real-device conformance test uses identical named inputs, literal
bias, and output aliases on CPU and the selected OpenCL GPU.

## Opt-in resident affine vectors

`ResidentAffinePlan` borrows three equal-length, little-endian F32
vectors for the input, scale and bias. Their length must be an exact
multiple of four bytes and at most 16 MiB per vector. An empty plan
returns empty output without a driver call. The plan describes flat
lanes and introduces no MatrixIR operation or wire-format change.

`OpenClExecutor::run_resident_affine` requires an `AffineDevice`. It
charges all four temporary buffers against the executor's existing
resident-byte and handle limits before making a driver call. It uploads
only the three inputs, launches one kernel, and downloads only the
result. Each lane rounds the product to binary32 using the existing Mul
kernel arithmetic, then adds the bias using the existing Add arithmetic.
The operation has distinct rounding steps and preserves the underlying
binary32 signed-zero, subnormal, infinity and NaN-class semantics.

The executor's ordinary Add/Mul registration, profile and dispatch
remain available with their original behavior. The native affine
constructor is explicit and requires successful affine compilation.
Native affine commands use the existing synchronous event wait with
checked event release. The caller supplies a trusted OpenCL driver
whose event identifies the corresponding enqueue.

The temporary buffers do not enter the executor's public buffer map.
On any failure the runner attempts each known temporary release once in
reverse order, continuing after a failed release. It discards staged
output until the readback and all releases succeed. The error reports
the command failure separately from ordered cleanup failures, including
completion-event release and release of a buffer whose allocation never
completed. An unconfirmed affine release disables later affine
calls on that executor. Native affine completion or release uncertainty
also disables the affected native queue. The native driver never retries
an unconfirmed release by dropping a potentially released handle.
