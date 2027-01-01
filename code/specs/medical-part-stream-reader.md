# Part descriptor to scoped identifier streams

The existing artifact transport verifies closed Part digests/lengths over a
reader.open(Part) interface. Native/object adapters commonly expose only
open(identifier), so passing them directly is an interface mismatch. Add the
pure `medical_artifact_transport.streams.PartStreamReader` bridge without changing
fetch, artifact identity, native admission or model acceptance.

Construct it with a tuple of1..48 exact Part descriptors and an explicit resource
provider exposing open(identifier) as a context manager of byte chunks. Reject
duplicate descriptor names before any provider call. open accepts only the exact
registered Part including name, digest and length; reject unknown/mutated Parts
before invoking the backend. Delegate only that Part's logical identifier.

Provider chunks are exact nonempty bytes up to1MiB, at most65536 chunks per open.
Partition them into the transport's existing64KiB CHUNK_BYTES without changing
byte order/content. This bridge handles scope/lifetime/chunk shape; existing
fetch still owns complete length/SHA/EOF verification. A bounded wrapper is not
proof the backend grants only the requested resource or is a host sandbox.

Close the provider context on success/failure/early exit. Detect and reject a
provider context suppressing a consumer/source exception; never turn suppressed
failure into a successful scope. Propagate normal unsuppressed provider errors.
Do not acquire paths, OS descriptors, clocks, SDKs, networking or any default
native provider. In-memory, conditional object and explicit native implementations
can provide the same narrow identifier stream contract.

Validate registered/unknown/mutated descriptors, duplicate/invalid populations,
large-chunk partitioning, invalid chunk type/size/empty, chunk-count bound,
context closure and exception suppression controls without monkey patching.
The private full83651TRAIN/896oldDEV/1024freshDEV adapter qualification motivated
this slice; it is not evidence that this new module or the complete trainer is
already integrated/qualified. No source corpora/model/numerical dependency added.
