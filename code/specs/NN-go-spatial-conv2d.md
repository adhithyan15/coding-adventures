# Go CPU valid Conv2D and adjoints

The native Go neural framework provides one valid spatial convolution
for [#20853](https://github.com/adhithyan15/coding-adventures/issues/20853).
The same kernel and bias are shared across images and positions.

## Geometry and layout

`Conv2DShape` has integer fields `Batch`, `InputHeight`, `InputWidth`,
`InputChannels`, `KernelHeight`, `KernelWidth`, `OutputChannels`,
`StrideHeight`, and `StrideWidth`.

The input is a contiguous row-major `[B,H,W,Cin]` binary64 slice.
The flat kernel uses `[KH,KW,Cin,Cout]`, with output channel the
innermost coordinate. The bias has one binary64 word per output
channel. Output uses contiguous `[B,OH,OW,Cout]`:

```text
OH = 1 + floor((H - KH) / StrideHeight)
OW = 1 + floor((W - KW) / StrideWidth)
Y[b,y,x,co] = sum(X[b,y*Sy+dy,x*Sx+dx,ci] * K[dy,dx,ci,co]) + bias[co]
```

Increasing `dy`, then `dx`, then `ci` determines the order of each
sum, with the innermost index changing first. Start each sum at
positive zero and add the bias after the taps. The kernel keeps its
authored order as valid cross-correlation. Strides skip positions and
discard incomplete trailing windows. Batch members remain independent.

## Go interface

`NewConv2D(shape Conv2DShape, kernel, bias []float64)` validates the
configuration and returns an immutable `*Conv2D` with detached parameter
copies. `Parameters()` returns owned kernel and bias slices.
`OutputShape() [4]int` gives the NHWC output dimensions.
`Forward(input []float64)` returns a detached output slice.

`Backward(input, upstream []float64)` returns owned
`Conv2DGradients` fields `Input`, `Kernel`, and `Bias`. Their
layouts match the corresponding primal operands. Visit output coordinates in
increasing flat NHWC order. For each output gradient g,
add g to its bias adjoint, add `g * K[dy,dx,ci,co]` to its input adjoint
and add `g * X[b,y*Sy+dy,x*Sx+dx,ci]` to its kernel adjoint. All adjoint
sums begin at positive zero. Uncovered input positions retain zero.
The backward call takes the caller's input independently of a prior
forward call. Callers can apply their optimizer to detached gradients
and construct an updated block.

Round each product and each addition separately to binary64. Refuse
nonfinite parameters, features, upstream values or any nonfinite
intermediate. A failed call returns no block, no output, or empty
gradients with `ErrConv2D`. A failed call preserves the immutable
block for a retry. An uninitialized block rejects execution.

## Explicit executor interfaces

Go callers can invoke the same layer through a selected executor.
`ForwardWithExecutor(ctx, executor, input)` accepts a
`Conv2DForwardExecutor` for inference.
`BackwardWithExecutor(ctx, executor, input, upstream)` accepts a
`Conv2DBackwardExecutor` for training. A caller may implement both
interfaces or choose independent providers. The backward request carries
the kernel, input and upstream values. These affine adjoints are
independent of the forward bias.

The methods check the layer's geometry, lengths and finite-value
admission before calling the provider. Requests own detached slices.
The provider hands off stable result slices. The wrapper checks exact
output and adjoint lengths and verifies that every result is finite
before copying the results to the caller. The direct Go methods use
binary64 arithmetic. A selected provider can impose narrower numeric or
geometry limits and return an error for inputs it cannot run.

A missing context or executor is a configuration error. The wrapper
checks for cancellation before request preparation, immediately before
invoking the provider and before returning a valid result. A provider
receives the same context and owns cancellation handling during its
work and resource cleanup. A provider error propagates
with its identity intact. A malformed result returns
`ErrConv2DExecutorResult`. A failure publishes no output, preserves
the immutable layer and permits another call.

## Bounds

- Batch is 1–256, image sides are 1–16, kernel sides are 1–5 and
  fit within their matching image side. Both channel widths are
  1–8. Independent strides may be 1 or 2.
- The direct tap count `B * OH * OW * Cout * KH * KW * Cin` is capped
  at 4,194,304 inclusive, before the constructor copies parameters.
  At most 524,288 input values, 524,288 output values, 1,600 kernel
  values and eight bias values are addressable. Per call, validate
  exact slice lengths and all admitted values before allocating
  results. Construction and execution use no dense spatial pack.
- Forward performs one product and accumulation per tap. Backward
  performs one product and accumulation for each of the two adjoints
  per tap and one bias accumulation per output coordinate.

Qualification covers asymmetric multiple-channel layouts and strides,
batched 5×5 feature maps, distinct forward and adjoint reference paths,
independent finite differences, ownership, overflow, admission, and
bounded native fuzz.

## Example

```go
conv, err := neuralframework.NewConv2D(neuralframework.Conv2DShape{
    Batch: 1, InputHeight: 2, InputWidth: 2, InputChannels: 1,
    KernelHeight: 2, KernelWidth: 2, OutputChannels: 1,
    StrideHeight: 1, StrideWidth: 1,
}, []float64{1, 2, 3, 4}, []float64{0.5})
if err != nil { panic(err) }
input := []float64{1, 2, 3, 4}
output, err := conv.Forward(input)
if err != nil { panic(err) }
gradient, err := conv.Backward(input, []float64{2})
if err != nil { panic(err) }
fmt.Println(output, gradient.Bias) // [30.5] [2]
```
