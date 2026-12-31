# MX04 — Observe Metal command-buffer completion

Apple clients can opt in to a synchronous completion observation through
`MetalCommandQueue::dispatch_with_completion`. It records and submits the same
compute pass as `dispatch`. The caller supplies the encoder closure, as before.
After the existing wait, the queue observes the command buffer it still owns.
The result contains no native references and can outlive the queue.

| Result | Meaning |
| --- | --- |
| `GpuInterval(MetalGpuInterval)` | The completed command buffer supplied a valid GPU interval. |
| `TimestampsUnavailable` | The buffer completed, but a timestamp selector is unavailable or an endpoint is zero. |
| `TimestampsInvalid` | The buffer completed, but its endpoints do not form a finite positive interval representable as a nonzero `Duration`. |
| `NotCompleted { status }` | Metal reported a status other than `MTLCommandBufferStatusCompleted` after the wait. Timestamp selectors are never queried for this result. |

The native adapter checks availability before calling `GPUStartTime` and
`GPUEndTime`. Those properties are `CFTimeInterval` values and report host
seconds corresponding to GPU execution. The endpoints must be finite and
positive, and the end must be strictly later than the start. The result keeps
both endpoints and their difference rounded to a Rust `Duration`. Native
intervals are available through supported 64-bit Apple ABIs.

Each interval covers one command buffer. Its encoders share that interval.
It excludes ordinary host command recording and wait overhead, and provides
no per-encoder attribution or hardware utilization. Host-only and skipped
operations have no GPU sample. A caller that compares GPU intervals with a
separate host clock owns any required alignment of the two clock domains.

`dispatch` still uses its original encoder, commit and wait sequence without
querying completion status or timestamps. The opt-in result has no effect on
command submission, resource ownership, existing creation failure behavior,
or the callback's unwind behavior. A callback unwind produces no telemetry.
The selected Metal queue supplies the only authority used by the adapter.
The code reads a fixed pair of properties on that queue's already-retained
command buffer, with no new host clock or native handle exposed to the caller.
This change leaves the executor protocol and MatrixIR operation timings alone.
