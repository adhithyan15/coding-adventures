# matrix-opencl

Opt-in OpenCL F32 Add and Mul executor for MatrixIR graphs. It uses the existing
placed graph and request/response types. The runtime caller supplies the
GPU device and retains its usual CPU executor.

With the `native-opencl` feature enabled, a trusted application can
open its OpenCL library and pass the owned library handle plus explicit
platform and GPU indices to `NativeDevice::from_library`. Start with
`matrix_runtime::Runtime::new(matrix_cpu::profile())`, then pass an
available device to `OpenClExecutor::attach`. The resulting executor
has a handler and an optional `LocalTransport` for in-process requests.

For F32 elementwise multiplication, construct a `NativeMulDevice` and
use `OpenClExecutor::attach_with_mul`. That attachment advertises Add
and Mul when both kernels are available. The default constructor and
attachment retain the Add-only profile. The [OpenCL F32 Mul spec](../../../specs/MX-opencl-f32-mul.md)
describes direct binary32 rounding and subnormal handling.

Upload the selected graph's input buffers, dispatch an admitted local
placement, and download the outputs in the same order the artifact
declares. The graph retains its original F32 constants and binding
names. Mixed-runtime packets can retain unused descriptors from other
devices. OpenCL's device limits apply to the bindings, constants and
operation operands and results referenced by each packet. Model import,
CPU fallback and inter-executor moves belong to the runtime caller.

The [OpenCL F32 Add spec](../../../specs/MX-opencl-f32-add.md) describes
the graph bounds, transactional buffer ownership, and signed-zero and
subnormal behavior. The feature tests use a mock device by default.
The ignored native test requires an explicit trusted library path and
platform/GPU indices.

Build the mock OpenCL driver on macOS to test command-completion failures
at the driver interface. Run these commands from the package directory.

```sh
mock_dir=$(mktemp -d)
cc -dynamiclib -Wall -Wextra -Werror -o "$mock_dir/libMockOpenCL.dylib" tests/fixtures/mock_opencl.c
OPENCL_MOCK_LIBRARY="$mock_dir/libMockOpenCL.dylib" cargo test --features native-opencl --test native_completion -- --ignored
```

The same fixture can be built with `cc -shared -fPIC` on Linux. It models
failed command completion independently of the physical GPU test.


## Resident affine vectors

Choose `NativeAffineDevice` to compile the optional resident affine kernel.
`ResidentAffinePlan` borrows equal little-endian F32 input, scale and bias
vectors. Call `run_resident_affine` on a compatible `OpenClExecutor` to run
one device kernel with separate binary32 multiplication and addition
rounding, then read back the final output. The four private buffers share
the executor's resource budget and stay outside the ordinary buffer map.
The call withholds its result if execution or confirmed cleanup fails.
