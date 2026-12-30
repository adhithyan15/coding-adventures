# MX06 — Live residency in local CUDA dispatch

[MX02](MX02-compute-ir.md) keeps tensor identity separate from buffer
placement. A [CUDA executor](MX06-cuda-executor.md) follows the current
residency during a local dispatch.

External inputs and uploaded constants begin at their declared starting
residencies. A successful compute output begins at the birth residency
recorded in the tensor table. Unary operations, both operands of binary
operations, and both matrices of a matrix multiplication read each
input from its current residency. Shapes and data types continue to
come from the tensor table.

A Transfer copies the complete tensor from its currently bound residency
to the destination, then updates that tensor's binding. A transfer with a
missing tensor, a source that differs from the live binding, or a byte count
that differs from the tensor's declared size fails before that copy. Free removes bindings to precisely the released
residency. A later Alloc of the same numeric BufferId starts a new
lifetime and does not bring back an old tensor binding. Bindings use the
complete executor and buffer pair. This permits a relocated tensor to
keep its identity even if a later compute reuses its original buffer
for a different tensor.

Scope is ordinary local CUDA graph dispatch. This contract adds no
capability bits or wire fields. Cross-executor transfers remain the
responsibility of the runtime coordinating those executors. Explicit
buffer-list specialised dispatch retains its own request contract.

A native driver run can execute the regression covering released and
reused birth buffers. A host-only test substitute for the loaded CUDA
Driver and NVRTC symbols can exercise the same Rust request, state,
argument and buffer paths. Such a test does not validate NVIDIA
hardware, NVRTC compilation, or numerical behavior of CUDA kernels.
