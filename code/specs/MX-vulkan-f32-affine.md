# MX — Device-resident Vulkan F32 affine

`F32AffinePlan` admits one fixed MatrixIR graph over three distinct
row-major F32 vectors in declaration order. The vectors are the sample,
coefficient, and intercept. The first operation multiplies sample by
coefficient. The second adds that product to the intercept. Only the
prediction is an output. There are no constants or additional operations.
Tensor IDs 0 through 4 are the three inputs, the intermediate, and the
prediction in that order. Each has shape `[N]` with 1 ≤ N ≤ 65,536.

`F32AffineExecutor` uses the caller's explicitly selected
`NativeF32AddDevice` through `F32AffineDriver`. The caller opts into
affine through this typed path. Device construction uses the existing F32
Add and Mul pipelines and the device's existing single-command slot.
No runtime placement capability is registered by the affine executor.
The two kernels round independently according to the
[F32 Mul](MX-vulkan-f32-mul.md) and [F32 Add](MX-vulkan-f32-add.md)
contracts. This preserves the word results of two separate kernel passes.

## Native recording

Upload the three input columns to bounded storage. Use two disjoint
storage-buffer spans in one arena for the intermediate and the prediction.
Each span has length `4*N`. The prediction starts at the first offset
after the intermediate aligned to the device's minimum storage-buffer
alignment or four bytes, whichever is larger. The admitted device
alignment is a power of two in [1, 256]. Arena size is at most 524,288
bytes. The logical input and arena extents together use at most
1,310,720 bytes, and the four native backing allocations use at most
4 MiB in total.

Record the multiply, an intermediate-span compute shader-write to
compute shader-read dependency, the add, and a prediction-span compute
shader-write to host-read dependency in one primary command buffer.
One submission uses one fence. Only the prediction span is mapped and
copied to the host, after the fence completes. The intermediate is
neither a graph output nor a readable result.

Validate the graph and all input lengths before native allocation.
Reserve the same device slot used for ordinary Add and Mul through
release. The recorder owns its private resources until successful
encoding, including when cancellation or failure follows the first
dispatch recording. Completion, device loss, and pending resource
quarantine use the ordinary [Vulkan completion rules](MX-vulkan-i32-add.md).
A failed or incomplete command publishes no result. A completed command
permits one successful exact-length affine readback.

## Conformance

Pin typed rejection before driver calls, layout and allocation bounds,
barrier order and exact spans, recorder cancellation and late refusal,
and the shared idle, busy, pending, and retired states. Compare the
selected physical device's named predictions against separate Vulkan
passes and native CPU. Exercise partial workgroups, maximal length, and
held-out model inputs. Record actual device and driver identity with any
timing evidence.
