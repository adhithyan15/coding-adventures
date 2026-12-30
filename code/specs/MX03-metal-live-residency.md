# Preserve live tensor residency in Metal graph dispatch

[MX02](MX02-compute-ir.md) separates logical tensors from placed buffer
locations. A Metal graph starts with the declared input and constant
locations. A compute op uses the current locations of its operands and
registers its result at the declared output location. After a successful
local transfer, subsequent consumers use the destination.

The Metal executor accepts local transfers whose source is the current
location and whose byte count is the tensor's full logical extent. Validate
the source and destination before changing a binding. A rejected copy
leaves the destination and binding unchanged.

Releasing an allocation removes the live bindings that still refer to it.
Reusing a buffer ID does not restore the retired tensor binding. A permitted
in-place operation may read and write the same physical buffer. Commands keep
the resources they bound during encoding through successful completion.

The runtime coordinates copies between executors. These rules apply to a
transfer placed inside one Metal dispatch and preserve the existing
[bounded submission contract](MX03-metal-command-batching.md).
