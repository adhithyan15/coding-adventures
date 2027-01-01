# MX02 — Active tensor descriptor projection

A placed graph may carry tensor descriptors whose IDs do not occur in the
packet. An executor preparing a dense packet can project its tensor table
to the descriptors referenced by that packet.

## Descriptor selection

A descriptor is active if its tensor ID occurs in any of these roles:

- An input port or an output port.
- A placed literal, including every replica.
- A Compute operand or result.
- A Transfer’s logical tensor reference.

Selection follows references throughout the packet. For example, an unused
input port and a Compute result that is later freed both remain active
because their IDs still occur. Alloc and Free reference only physical
residencies. A MatrixIR Const's literal ordinal refers to its position in
the literal table, independent of the output's tensor ID.

The dense table retains active descriptors in the original table order.
Its IDs are consecutive from zero. Shape, dtype and the descriptor's
stored residency are copied exactly. The old-to-new vector is indexed by
original table position and contains the projected ID for active rows or
`None` for the other rows.

## Rust API and validation

`ComputeGraph::project_active_descriptors(&self)` returns an
`ActiveDescriptorProjection { tensors, old_to_new }` or a
`ComputeIrError`. It checks the existing format and indexed descriptor-table
invariants before looking up references. It checks input ports, output ports,
literal entries and placed operations in that order. Inside a Compute, it
visits inputs in MatrixIR operand order before the output. A missing row uses
the existing port/literal or operation reference error, as appropriate.

This is an indexed-table check. Full ComputeIR validation and any backend
extent or capability admission are separate steps. The input graph is
borrowed. The output contains the dense table and lookup vector.

A packet emitter can apply the map to each occurrence in the original
schedule. It must retain input, output and literal order, including duplicate
occurrences, and copy the original port descriptors before changing their IDs.
An output's final residency may differ from its row in the tensor table.
Keep literal payloads, literal ordinals, physical buffer IDs, lifetimes and
operation timing annotations in their original order when rebinding a packet.
