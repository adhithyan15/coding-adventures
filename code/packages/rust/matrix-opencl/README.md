# matrix-opencl

Opt-in OpenCL F32 Add executor for MatrixIR graphs. It uses the existing
placed graph and request/response types. The runtime caller supplies the
GPU device and retains its usual CPU executor.

With the `native-opencl` feature enabled, a trusted application can
open its OpenCL library and pass the owned library handle plus explicit
platform and GPU indices to `NativeDevice::from_library`. Start with
`matrix_runtime::Runtime::new(matrix_cpu::profile())`, then pass an
available device to `OpenClExecutor::attach`. The resulting executor
has a handler and an optional `LocalTransport` for in-process requests.

Upload the selected graph's input buffers, dispatch an admitted local
placement, and download the outputs in the same order the artifact
declares. The graph retains its original F32 constants and binding
names. Model import, CPU fallback and inter-executor moves belong to
the runtime caller.

The [OpenCL F32 Add spec](../../../specs/MX-opencl-f32-add.md) describes
the graph bounds, transactional buffer ownership, and signed-zero and
subnormal behavior. The feature tests use a mock device by default.
The ignored native test requires an explicit trusted library path and
platform/GPU indices.
