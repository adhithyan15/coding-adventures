# matrix-vulkan

`matrix-vulkan` runs a MatrixIR graph with one wrapping I32 Add on a selected
Vulkan 1.1 compute queue. It accepts two equal vectors of 1 to 65,536 words
encoded as little-endian bytes. The default build provides graph validation
and the driver interface. The `native-vulkan` feature adds the offscreen
Vulkan adapter.

## Run on a selected device

1. Build the MatrixIR graph with two I32 inputs of shape `[N]`, one `Add`, and
   the result as its sole output. Pass the graph to `I32AddPlan::from_graph`.
2. Load a trusted Vulkan implementation in the application. Pass its
   `VulkanEntry` and the physical device and compute queue family indices to
   `NativeDevice::from_entry`. Set `allow_cpu` only if a CPU Vulkan device is
   acceptable. Check `device_info()` for the selected identity.
3. Construct `I32AddExecutor::new(device)` and call
   `submit(plan, [&left, &right])` in graph input order. Use `wait(timeout_ns)`
   to poll or wait for the result. `Readback::Pending` retains the current
   command so the caller can wait again.

Each job reserves a single per-device slot through command destruction.
Dropping a pending native command drains the device. If the driver cannot
confirm completion, the adapter retires the device and retains the bounded
native resources until process exit. See the [Vulkan Add specification](../../../specs/MX-vulkan-i32-add.md).

## Test

Run both Cargo recipes in `BUILD` to exercise admission, target selection,
and command lifecycle faults. The physical Vulkan fixture takes an absolute
path to a trusted driver or loader and an explicit target selection.

```sh
MATRIX_VULKAN_TEST_LIBRARY=/absolute/path/to/vulkan-library \
MATRIX_VULKAN_TEST_DEVICE=0 MATRIX_VULKAN_TEST_QUEUE=0 \
cargo test -p matrix-vulkan --locked --features native-vulkan --test native -- --ignored --nocapture
```

Set `MATRIX_VULKAN_TEST_ALLOW_CPU=1` for a selected software Vulkan
implementation. The fixture prints the device type and checks every output
word against the native CPU executor.
