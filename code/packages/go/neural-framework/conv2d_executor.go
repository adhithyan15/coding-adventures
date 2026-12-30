package neuralframework

import (
	"context"
	"errors"
)

// ErrConv2DExecutor identifies a missing context or executor.
var ErrConv2DExecutor = errors.New("Conv2D execution requires a context and executor")

// ErrConv2DExecutorResult identifies a nonfinite or incorrectly sized result.
var ErrConv2DExecutorResult = errors.New("invalid Conv2D executor result")

// Conv2DForwardRequest contains detached NHWC input, kernel and bias data for
// one affine convolution. The kernel is in [KH, KW, Cin, Cout] order.
type Conv2DForwardRequest struct {
	Shape               Conv2DShape
	Input, Kernel, Bias []float64
}

// Conv2DBackwardRequest contains detached NHWC input and upstream data plus the
// kernel. The affine adjoints do not depend on the forward bias.
type Conv2DBackwardRequest struct {
	Shape                   Conv2DShape
	Input, Kernel, Upstream []float64
}

// Conv2DForwardExecutor computes one affine feature map. The implementation
// owns resource cleanup, observes ctx, and hands off stable result data.
type Conv2DForwardExecutor interface {
	ForwardConv2D(context.Context, Conv2DForwardRequest) ([]float64, error)
}

// Conv2DBackwardExecutor computes all three affine adjoints in the layouts of
// their corresponding inputs. The implementation owns resource cleanup,
// observes ctx, and hands off stable result data.
type Conv2DBackwardExecutor interface {
	BackwardConv2D(context.Context, Conv2DBackwardRequest) (Conv2DGradients, error)
}

// ForwardWithExecutor validates and evaluates a feature map through executor.
// It returns an owned result only after validating all values and the context.
func (conv *Conv2D) ForwardWithExecutor(ctx context.Context, executor Conv2DForwardExecutor, input []float64) ([]float64, error) {
	if ctx == nil || executor == nil {
		return nil, ErrConv2DExecutor
	}
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	if !conv.validInputShape(input) || !finiteConv2DValues(input) {
		return nil, ErrConv2D
	}

	kernel, bias := conv.Parameters()
	request := Conv2DForwardRequest{
		Shape: conv.shape, Input: append([]float64(nil), input...), Kernel: kernel, Bias: bias,
	}
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	result, err := executor.ForwardConv2D(ctx, request)
	if err != nil {
		return nil, err
	}
	if len(result) != conv.outputElements() || !finiteConv2DValues(result) {
		return nil, ErrConv2DExecutorResult
	}
	output := append([]float64(nil), result...)
	if err := ctx.Err(); err != nil {
		return nil, err
	}
	return output, nil
}

// BackwardWithExecutor validates and evaluates the three affine adjoints
// through executor. A failed call returns empty gradients and leaves the
// layer available for another call.
func (conv *Conv2D) BackwardWithExecutor(ctx context.Context, executor Conv2DBackwardExecutor, input, upstream []float64) (Conv2DGradients, error) {
	if ctx == nil || executor == nil {
		return Conv2DGradients{}, ErrConv2DExecutor
	}
	if err := ctx.Err(); err != nil {
		return Conv2DGradients{}, err
	}
	if !conv.validInputShape(input) || len(upstream) != conv.outputElements() ||
		!finiteConv2DValues(input) || !finiteConv2DValues(upstream) {
		return Conv2DGradients{}, ErrConv2D
	}

	request := Conv2DBackwardRequest{
		Shape:    conv.shape,
		Input:    append([]float64(nil), input...),
		Kernel:   append([]float64(nil), conv.kernel...),
		Upstream: append([]float64(nil), upstream...),
	}
	if err := ctx.Err(); err != nil {
		return Conv2DGradients{}, err
	}
	result, err := executor.BackwardConv2D(ctx, request)
	if err != nil {
		return Conv2DGradients{}, err
	}
	if len(result.Input) != len(input) || len(result.Kernel) != len(conv.kernel) || len(result.Bias) != len(conv.bias) ||
		!finiteConv2DValues(result.Input) || !finiteConv2DValues(result.Kernel) || !finiteConv2DValues(result.Bias) {
		return Conv2DGradients{}, ErrConv2DExecutorResult
	}
	gradients := Conv2DGradients{
		Input:  append([]float64(nil), result.Input...),
		Kernel: append([]float64(nil), result.Kernel...),
		Bias:   append([]float64(nil), result.Bias...),
	}
	if err := ctx.Err(); err != nil {
		return Conv2DGradients{}, err
	}
	return gradients, nil
}
