# MX — Offscreen Vulkan I32 Add

The `matrix-vulkan` crate executes one tightly bounded
[MatrixIR](MX01-matrix-ir.md) graph on a selected Vulkan compute queue.
Take two I32 vectors, perform elementwise wrapping addition, and return
one tensor in little-endian bytes. The shape is [N] for
1 ≤ N ≤ 65,536. Each invocation adds two 32-bit words modulo 2^32.
The selected driver executes out of a private command pool and
publishes the result after its fence signals.

## Admission and selection

`I32AddPlan::from_graph` admits exactly two distinct graph inputs,
one I32 Add with those operands, one matching result, and three
consistent tensor-table entries. Tensor IDs 0 and 1 are the inputs in
declaration order, and ID 2 is the result. The declared input order controls
the byte payload order. The plan records the word count, and
`I32AddExecutor::submit` checks both payload sizes before calling the
driver. A zero-length vector, unsupported graph, mismatched tensor or
invalid payload is an ordinary error.

The default library accepts an injected `AddDriver`. The optional
native feature consumes an owned `ash::Entry` selected by the
application. The caller supplies a physical-device index, a compute
queue-family index, and explicit permission if a CPU Vulkan
implementation is acceptable. A candidate must support Vulkan 1.1, a
64-invocation compute workgroup, sufficient workgroups and storage
range, and host-visible coherent storage memory. A native device
reports its name, device type, and vendor and device IDs. Device and
queue selection failures remain observable to the caller so it can
choose an existing CPU path.

The native adapter builds one fixed WGSL shader using the pinned Naga
validator and SPIR-V emitter. The shader uses unsigned arithmetic to
preserve the I32 wrapping bit pattern. It dispatches ceil(N/64)
workgroups and checks the output storage length before any lane access.
Each storage buffer has the exact logical extent, at most 256 KiB.
The adapter allows up to 1 MiB of backing memory per buffer to
accommodate driver alignment. The three job buffers use at most
3 MiB of backing memory.

## Ownership and completion

An executor owns at most one submitted command. The native device
also reserves one slot from preparation through command destruction,
including for direct `AddDriver` calls. Preparation creates the
command's input and output storage, descriptor set, command pool and fence.
The driver retains command resources until completion. After a
successful submit, a bounded wait can report pending. Pending work
retains its resources and admits no second submit. A wait error whose
completion remains uncertain also leaves the command in place for
recovery by a later wait.

A successful fence wait allows readback. The command records an
explicit device-write to host-read memory dependency on the result
buffer. Readback must fill the declared extent before output is
published. A terminal device loss ends the current attempt and retires
the executor. No bytes are published for failed readback or device
loss. The native adapter releases a finished command in dependency
order. The native destructor drains pending commands before releasing
their resources. If the drain returns an indeterminate error, the
adapter retires the device and checks the command's own fence. A signaled
fence or terminal device loss allows command release. Otherwise it
keeps the bounded submission and its device and loader alive for the
rest of the process.

This slice consumes a logical graph directly. Graph placement,
executor registration, inter-device transfers, and fallback are
provided by surrounding runtime interfaces when this backend expands.

## Conformance

Bitwise tests cover wrapping, both signed extrema, graph and payload
admission, and lengths on both sides of the workgroup boundary.
Injected-driver tests verify selection, pre-submit and post-submit
failures, timeout retention, recovery, readback refusal, and resource
release. Native validation uses an explicitly supplied Vulkan
implementation and names the selected Vulkan device. Record physical
GPU and software Vulkan runs separately.
