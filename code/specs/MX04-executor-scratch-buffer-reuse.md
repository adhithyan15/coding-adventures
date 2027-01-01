# MX04 scratch buffer reuse for synchronous executors

## Scope

An application may opt into an executor-owned scratch buffer pool when constructing a MatrixCPU or eager MatrixMetal endpoint. The pool owns the backing for one endpoint's ordinary protocol buffer IDs. It owns no tensor graph, model state, remote resource, or runtime reservation. Default constructors keep a direct backing map. No protocol message, wire format, executor profile, default planner, or operator is changed.

This pool differs from MX03 local buffer release settlement. The existing settlement API helps callers resolve the disposition of a release. The scratch pool is internal ownership for a synchronous endpoint. A `FreeBuffer` call invalidates the existing ID, and a later allocation receives a distinct ID even if the backing is reused.

## Limits and ownership

The caller sets an overall requested-payload byte cap, a retained-payload byte cap, a live buffer count cap, and a retained buffer count cap. The overall cap and live count cap must be positive. The retained byte cap must not exceed the overall byte cap. Either zero retained limit disables recycling of released payloads. A zero-length live CPU buffer still occupies a live entry and cannot occupy a retained entry.

A pool may reuse an exactly sized backing after a release or when an allocation resets an already-live ID of the same extent. Before that backing is exposed, it is zeroed across the complete extent. Reuse does not change the logical byte ranges visible to upload and download. Freeing an unknown ID leaves the pool unchanged.

For a differently sized replacement, the old backing remains owned and the old ID stays readable until allocation succeeds. The overall cap admits both the old and the proposed payload. The implementation may drop cached backing before asking for fresh backing. A capacity refusal or a failed native allocation leaves all live IDs and bytes unchanged. It may have evicted already-released cached backing. A raw dispatch error may leave effects from earlier completed operations. Scratch allocation does not add graph-wide rollback. A local caller continues to own its reservation cleanup and publishes output only after validating its readbacks.

The shared implementation accepts backing factories and reset callbacks from the executor adapters. They must preserve the backing extent and capacity while a value is stored. A caught failure during a cached reset keeps that backing hidden and charged until a later complete reset. Accounting for replaced or evicted values is settled before dropping them.

An endpoint serializes allocation, free, dispatch and observation through its state lock. An ordinary eager Metal command returns after its command buffer completes. The endpoint cannot zero or reuse that backing before completion. An externally supplied specialized callback must obey the same synchronous lifetime contract. The pool does not enable a queued or deferred-free Metal path.

## Accounting

The pool reports live, retained, and all owned requested bytes with separate high-water marks. The total owned high-water mark also includes temporary ownership of both old and new backing during a successful replacement. The pool tracks live and retained counts and peaks, fresh backing allocations, reuses, evictions, allocation refusals, and bytes explicitly zeroed on reuse. A reader obtains a coherent snapshot under the executor lock. Clearing retained buffers preserves live IDs and historical peaks.

Owned backing bytes are separately reported using CPU vector capacity or the resource allocation size of owned Metal buffers. Admission uses requested bytes because backing and driver padding are implementation dependent. Metal can also report its device allocation counter for the same bound device. The native adapter uses the allocation telemetry available on macOS 10.13 or later, or iOS 11 or later. A pooled endpoint checks the device-level counter at initialization. Each fresh pooled Metal buffer checks its resource allocation property, and an unavailable resource property refuses that allocation. A direct executor retains its existing support and reports unavailable device telemetry explicitly. These counters omit process memory and graph temporaries outside the store. Device allocation may include resources that the scratch pool does not own.

## Acceptance

Generated allocation, replacement, upload, free and trim sequences must agree with an independent visible-byte model. Test exact cap equality, a one-byte deficit during graph dispatch, invalid limits, zero-length entry accounting, unknown IDs, overflow, an injected backing allocation failure and exact retry. On CPU and physical eager Metal, replay the same F32 negative graph including signed zeros with both endpoint modes. Compare all output bytes, confirm zeroed recycling and cleanup after a malformed late readback, and sample native allocation before retention and after trimming.
