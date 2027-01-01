# MX04 — Resident F32 affine stages

## Contract

On a selected synchronous endpoint, run a row-major F32 matrix multiply
followed by a separate same-shape F32 add. Given feature shape
`[rows, inner]`, weight shape `[inner, columns]` and addend shape
`[rows, columns]`, the first dispatch writes the product to a resident
intermediate. The second dispatch consumes that exact executor and buffer ID.
The host reads the final result once after both dispatch acknowledgements.
The staged graphs contain no transfers or embedded tensor payloads.

The caller reserves five distinct buffer IDs on the same endpoint. It owns
their lifetime and supplies the exact input contents and extents before
running the plan. The two destination IDs may begin as placeholders. Each
dispatch allocates its destination under the corresponding reserved ID.
Inputs are read-only for the attempt. The intermediate and final output are
private staging buffers kept distinct from committed state. The caller
keeps exclusive use of the reservations and frees them after the last
completed attempt.

Admission requires nonzero dimensions, at most 16 MiB per tensor, and
an endpoint profile supporting both operations, F32, and the shape. Both
placed graphs pass ComputeIR validation before the first request. Execution
takes two distinct job IDs. It advances to the second stage only when the
first reply reports the first job complete. It requests final readback only
when the second reply reports the second job complete. Readback must carry
the final buffer ID and exact byte extent. A failure returns no candidate.

The injected endpoint has synchronous completion semantics. It may refuse
before execution or lose an acknowledgement after a completed operation.
When it returns, the request has no outstanding device effects. If an
adapter cannot make that determination it must settle or retire its
endpoint before permitting replay or releasing buffers. A caller can
retry the entire plan using the same immutable inputs and reserved IDs
with a fresh job pair. A new attempt overwrites staging. The caller
publishes durable training state after validation.

## Verification

Exercise ordinary native CPU and Metal dispatch with an independent dyadic
F64 reference, then compare exact F32 output bytes. Check both placed
graphs share intermediate residency and emit no intermediate upload,
download or transfer. Inject refusal before the second dispatch and loss
of its acknowledgement after actual completion. Replay from preserved
inputs and compare against the uninterrupted run. Keep a committed result
outside staging to verify publication happens only after complete readback.
Backend-internal allocation and copying are outside the inter-stage
boundary measured here.
