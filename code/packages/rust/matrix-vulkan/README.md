# matrix-vulkan

`matrix-vulkan` runs wrapping I32 Add, binary32 Add and Mul, and a fixed
binary32 affine graph on a selected Vulkan 1.1 compute queue. It accepts
equal vectors of 1 to 65,536 little-endian words. The default build
provides graph validation and driver interfaces. The `native-vulkan`
feature adds the offscreen Vulkan adapter.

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

For multiplication, build the graph with two F32 inputs and one `Mul`, then
call `F32MulPlan::from_graph`. Use `NativeMulDevice::from_entry` and
`F32MulExecutor::new(device)`. Submission and readback use the same graph
input order and completion contract as Add. The native device shares one
command slot across both kernels. Exact rounding, signed zeros, and the
canonical quiet NaN are specified in the [Vulkan Mul specification](../../../specs/MX-vulkan-f32-mul.md).

For binary32 addition, build the F32 vector graph with one `Add` and call
`F32AddPlan::from_graph`. Use `NativeF32AddDevice::from_entry` and
`F32AddExecutor::new(device)`. This native device also exposes the I32 Add
and F32 Mul driver interfaces, sharing one command slot across the three
kernels. See the [Vulkan F32 Add specification](../../../specs/MX-vulkan-f32-add.md)
for the signed-zero, rounding, and underflow rules.

For a device-resident `sample * coefficient + intercept`, declare the
three F32 vector inputs in that order, followed by `Mul` and `Add` with
only the prediction exposed. Pass the graph to `F32AffinePlan::from_graph`
and construct `F32AffineExecutor::new(device)` with a selected
`NativeF32AddDevice`. Submit sample, coefficient, and intercept bytes in
declaration order. One command keeps the product on the device and yields
the prediction after its fence signals. The [Vulkan F32 affine specification](../../../specs/MX-vulkan-f32-affine.md)
covers admission and command ownership.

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

With the same device settings, run the named F32 fixture with
`--test native_mul selected_device_replays_named_signal_and_gain_and_shares_the_command_slot -- --ignored --nocapture`.
The same fixture also runs an external corpus when the caller sets
`MATRIX_VULKAN_MUL_TEST_CORPUS`, `MATRIX_VULKAN_MUL_TEST_EXPECTED`, and
`MATRIX_VULKAN_MUL_TEST_OBSERVED`. Each corpus dispatch contains a
little-endian u32 word count followed by that many left and right words in
separate contiguous columns. The expected and observed files hold the
concatenated output words. The observed path must be new.

Run the named F32 Add fixture with
`--test native_f32_add -- --ignored --nocapture` and the same Vulkan device
settings. For its external corpus, use the same binary layout and set
`MATRIX_VULKAN_F32_ADD_TEST_CORPUS`, `MATRIX_VULKAN_F32_ADD_TEST_EXPECTED`, and
`MATRIX_VULKAN_F32_ADD_TEST_OBSERVED`.

Run the named affine fixture with `--test native_affine -- --ignored --nocapture`.
Its external corpus uses three contiguous input columns (sample,
coefficient, intercept) per record. Set `MATRIX_VULKAN_F32_AFFINE_TEST_CORPUS`,
`MATRIX_VULKAN_F32_AFFINE_TEST_EXPECTED`, and
`MATRIX_VULKAN_F32_AFFINE_TEST_OBSERVED`.
