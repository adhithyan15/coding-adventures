package neuralframework

import (
	"context"
	"errors"
	"math"
	"reflect"
	"testing"
)

type forwardConv2DFunc func(context.Context, Conv2DForwardRequest) ([]float64, error)

func (f forwardConv2DFunc) ForwardConv2D(ctx context.Context, request Conv2DForwardRequest) ([]float64, error) {
	return f(ctx, request)
}

type backwardConv2DFunc func(context.Context, Conv2DBackwardRequest) (Conv2DGradients, error)

func (f backwardConv2DFunc) BackwardConv2D(ctx context.Context, request Conv2DBackwardRequest) (Conv2DGradients, error) {
	return f(ctx, request)
}

func executorConv2DFixture(t testing.TB) (*Conv2D, Conv2DShape, []float64, []float64) {
	t.Helper()
	shape := Conv2DShape{
		Batch: 1, InputHeight: 2, InputWidth: 2, InputChannels: 1,
		KernelHeight: 2, KernelWidth: 2, OutputChannels: 1, StrideHeight: 1, StrideWidth: 1,
	}
	layer, err := NewConv2D(shape, []float64{1, 2, 3, 4}, []float64{0.5})
	if err != nil {
		t.Fatal(err)
	}
	return layer, shape, []float64{1, 2, 3, 4}, []float64{2}
}

func TestConv2DExecutorOwnsRequestsAndResults(t *testing.T) {
	conv, shape, input, upstream := executorConv2DFixture(t)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	feature := []float64{30.5}
	forward := forwardConv2DFunc(func(given context.Context, request Conv2DForwardRequest) ([]float64, error) {
		if given != ctx || request.Shape != shape || !reflect.DeepEqual(request.Input, input) ||
			!reflect.DeepEqual(request.Kernel, []float64{1, 2, 3, 4}) || !reflect.DeepEqual(request.Bias, []float64{0.5}) {
			t.Fatalf("unexpected forward request %+v", request)
		}
		request.Input[0], request.Kernel[0], request.Bias[0] = 9, 9, 9
		return feature, nil
	})
	result, err := conv.ForwardWithExecutor(ctx, forward, input)
	feature[0] = 11
	if err != nil || !reflect.DeepEqual(result, []float64{30.5}) {
		t.Fatalf("detached feature = %v, %v", result, err)
	}

	reply := Conv2DGradients{Input: []float64{2, 4, 6, 8}, Kernel: []float64{2, 4, 6, 8}, Bias: []float64{2}}
	backward := backwardConv2DFunc(func(given context.Context, request Conv2DBackwardRequest) (Conv2DGradients, error) {
		if given != ctx || request.Shape != shape || !reflect.DeepEqual(request.Input, input) ||
			!reflect.DeepEqual(request.Kernel, []float64{1, 2, 3, 4}) || !reflect.DeepEqual(request.Upstream, upstream) {
			t.Fatalf("unexpected backward request %+v", request)
		}
		request.Input[0], request.Kernel[0], request.Upstream[0] = 9, 9, 9
		return reply, nil
	})
	got, err := conv.BackwardWithExecutor(ctx, backward, input, upstream)
	reply.Input[0], reply.Kernel[0], reply.Bias[0] = 11, 11, 11
	want, directErr := conv.Backward(input, upstream)
	if err != nil || directErr != nil || !reflect.DeepEqual(got, want) {
		t.Fatalf("detached adjoints = %+v, %v, want %+v", got, err, want)
	}
	if !reflect.DeepEqual(input, []float64{1, 2, 3, 4}) || !reflect.DeepEqual(upstream, []float64{2}) {
		t.Fatal("executor changed caller inputs")
	}
	kernel, bias := conv.Parameters()
	if !reflect.DeepEqual(kernel, []float64{1, 2, 3, 4}) || !reflect.DeepEqual(bias, []float64{0.5}) {
		t.Fatal("executor changed immutable parameters")
	}
}

func TestConv2DExecutorRejectsBeforeCallingProvider(t *testing.T) {
	conv, _, input, upstream := executorConv2DFixture(t)
	ctx := context.Background()
	done, cancel := context.WithCancel(ctx)
	cancel()
	f := forwardConv2DFunc(func(context.Context, Conv2DForwardRequest) ([]float64, error) {
		t.Fatal("invalid forward reached provider")
		return nil, nil
	})
	b := backwardConv2DFunc(func(context.Context, Conv2DBackwardRequest) (Conv2DGradients, error) {
		t.Fatal("invalid backward reached provider")
		return Conv2DGradients{}, nil
	})
	var zero *Conv2D
	for _, item := range []struct {
		layer    *Conv2D
		context  context.Context
		executor Conv2DForwardExecutor
		input    []float64
		want     error
	}{
		{conv, nil, f, input, ErrConv2DExecutor},
		{conv, ctx, nil, input, ErrConv2DExecutor},
		{conv, done, f, input, context.Canceled},
		{conv, ctx, f, input[:3], ErrConv2D},
		{conv, ctx, f, []float64{0, 0, 0, math.NaN()}, ErrConv2D},
		{zero, ctx, f, input, ErrConv2D},
	} {
		got, err := item.layer.ForwardWithExecutor(item.context, item.executor, item.input)
		if got != nil || !errors.Is(err, item.want) {
			t.Fatalf("forward %v, %v, expected %v", got, err, item.want)
		}
	}
	for _, item := range []struct {
		layer    *Conv2D
		context  context.Context
		executor Conv2DBackwardExecutor
		input    []float64
		upstream []float64
		want     error
	}{
		{conv, nil, b, input, upstream, ErrConv2DExecutor},
		{conv, ctx, nil, input, upstream, ErrConv2DExecutor},
		{conv, done, b, input, upstream, context.Canceled},
		{conv, ctx, b, input, nil, ErrConv2D},
		{conv, ctx, b, input, []float64{math.Inf(1)}, ErrConv2D},
		{conv, ctx, b, []float64{0, 0, 0, math.NaN()}, upstream, ErrConv2D},
		{zero, ctx, b, input, upstream, ErrConv2D},
	} {
		got, err := item.layer.BackwardWithExecutor(item.context, item.executor, item.input, item.upstream)
		if !reflect.DeepEqual(got, Conv2DGradients{}) || !errors.Is(err, item.want) {
			t.Fatalf("backward %+v, %v, expected %v", got, err, item.want)
		}
	}
}

func TestConv2DExecutorFaultsPublishNothingAndPermitRetry(t *testing.T) {
	conv, _, input, upstream := executorConv2DFixture(t)
	ctx := context.Background()
	injected := errors.New("executor lost the reply")
	feature, _ := conv.Forward(input)
	gradients, _ := conv.Backward(input, upstream)

	for _, item := range []struct {
		result []float64
		err    error
		want   error
	}{
		{feature, injected, injected},
		{nil, nil, ErrConv2DExecutorResult},
		{[]float64{1, 2}, nil, ErrConv2DExecutorResult},
		{[]float64{math.Inf(1)}, nil, ErrConv2DExecutorResult},
	} {
		fault := forwardConv2DFunc(func(context.Context, Conv2DForwardRequest) ([]float64, error) {
			return item.result, item.err
		})
		got, err := conv.ForwardWithExecutor(ctx, fault, input)
		if got != nil || !errors.Is(err, item.want) {
			t.Fatalf("forward fault: %v, %v", got, err)
		}
	}
	for _, item := range []struct {
		result Conv2DGradients
		err    error
		want   error
	}{
		{gradients, injected, injected},
		{Conv2DGradients{nil, gradients.Kernel, gradients.Bias}, nil, ErrConv2DExecutorResult},
		{Conv2DGradients{gradients.Input, nil, gradients.Bias}, nil, ErrConv2DExecutorResult},
		{Conv2DGradients{gradients.Input, gradients.Kernel, nil}, nil, ErrConv2DExecutorResult},
		{Conv2DGradients{gradients.Input, gradients.Kernel, []float64{math.NaN()}}, nil, ErrConv2DExecutorResult},
	} {
		fault := backwardConv2DFunc(func(context.Context, Conv2DBackwardRequest) (Conv2DGradients, error) {
			return item.result, item.err
		})
		got, err := conv.BackwardWithExecutor(ctx, fault, input, upstream)
		if !reflect.DeepEqual(got, Conv2DGradients{}) || !errors.Is(err, item.want) {
			t.Fatalf("backward fault: %+v, %v", got, err)
		}
	}

	fCtx, stopForward := context.WithCancel(ctx)
	defer stopForward()
	faultForward := forwardConv2DFunc(func(context.Context, Conv2DForwardRequest) ([]float64, error) {
		stopForward()
		return feature, nil
	})
	if got, err := conv.ForwardWithExecutor(fCtx, faultForward, input); got != nil || !errors.Is(err, context.Canceled) {
		t.Fatalf("canceled forward returned %v, %v", got, err)
	}
	bCtx, stopBackward := context.WithCancel(ctx)
	defer stopBackward()
	faultBackward := backwardConv2DFunc(func(context.Context, Conv2DBackwardRequest) (Conv2DGradients, error) {
		stopBackward()
		return gradients, nil
	})
	if got, err := conv.BackwardWithExecutor(bCtx, faultBackward, input, upstream); !reflect.DeepEqual(got, Conv2DGradients{}) || !errors.Is(err, context.Canceled) {
		t.Fatalf("canceled backward returned %+v, %v", got, err)
	}

	retryForward := forwardConv2DFunc(func(context.Context, Conv2DForwardRequest) ([]float64, error) {
		return feature, nil
	})
	retryBackward := backwardConv2DFunc(func(context.Context, Conv2DBackwardRequest) (Conv2DGradients, error) {
		return gradients, nil
	})
	got, err := conv.ForwardWithExecutor(ctx, retryForward, input)
	actual, backwardErr := conv.BackwardWithExecutor(ctx, retryBackward, input, upstream)
	if err != nil || backwardErr != nil || !reflect.DeepEqual(got, feature) || !reflect.DeepEqual(actual, gradients) {
		t.Fatalf("retry forward %v, %v; backward %+v, %v", got, err, actual, backwardErr)
	}
}

func FuzzConv2DExecutorAdmission(f *testing.F) {
	f.Add(byte(0), byte(0), byte(0), uint64(0))
	f.Add(byte(4), byte(3), byte(3), math.Float64bits(math.Inf(1)))
	f.Add(byte(0), byte(0), byte(0), math.Float64bits(math.NaN()))
	f.Fuzz(func(t *testing.T, imageDelta, kernelDelta, biasDelta byte, bits uint64) {
		conv, _, input, upstream := executorConv2DFixture(t)
		ctx := context.Background()
		imageLen := 4 + int(imageDelta%7)
		kernelLen := 4 + int(kernelDelta%7)
		biasLen := 1 + int(biasDelta%7)
		value := math.Float64frombits(bits)
		executor := backwardConv2DFunc(func(context.Context, Conv2DBackwardRequest) (Conv2DGradients, error) {
			gradient := Conv2DGradients{
				Input: make([]float64, imageLen), Kernel: make([]float64, kernelLen), Bias: make([]float64, biasLen),
			}
			gradient.Input[0], gradient.Kernel[0], gradient.Bias[0] = value, value, value
			return gradient, nil
		})
		got, err := conv.BackwardWithExecutor(ctx, executor, input, upstream)
		accepted := imageLen == 4 && kernelLen == 4 && biasLen == 1 &&
			(bits>>52)&0x7ff != 0x7ff
		if !accepted {
			if !errors.Is(err, ErrConv2DExecutorResult) || !reflect.DeepEqual(got, Conv2DGradients{}) {
				t.Fatalf("malformed grad published %+v, %v", got, err)
			}
			return
		}
		if err != nil || len(got.Input) != 4 || len(got.Kernel) != 4 || len(got.Bias) != 1 ||
			math.Float64bits(got.Input[0]) != bits || math.Float64bits(got.Kernel[0]) != bits ||
			math.Float64bits(got.Bias[0]) != bits {
			t.Fatalf("valid grad changed %+v, %v", got, err)
		}
	})
}

// The first check admits preparation. The second check observes cancellation
// before the provider can be called, independent of scheduler timing.
type conv2DPreparationCancellation struct {
	context.Context
	cancel context.CancelFunc
	checks int
}

func (c *conv2DPreparationCancellation) Err() error {
	c.checks++
	if c.checks == 2 {
		c.cancel()
	}
	return c.Context.Err()
}

func TestConv2DExecutorCancellationDuringPreparation(t *testing.T) {
	conv, _, input, upstream := executorConv2DFixture(t)
	ctx, cancel := context.WithCancel(context.Background())
	defer cancel()
	beforeForward := &conv2DPreparationCancellation{Context: ctx, cancel: cancel}
	f := forwardConv2DFunc(func(context.Context, Conv2DForwardRequest) ([]float64, error) {
		t.Fatal("canceled forward reached provider")
		return nil, nil
	})
	if got, err := conv.ForwardWithExecutor(beforeForward, f, input); got != nil || !errors.Is(err, context.Canceled) {
		t.Fatalf("forward preparation cancellation = %v, %v", got, err)
	}

	ctx, cancel = context.WithCancel(context.Background())
	defer cancel()
	beforeBackward := &conv2DPreparationCancellation{Context: ctx, cancel: cancel}
	b := backwardConv2DFunc(func(context.Context, Conv2DBackwardRequest) (Conv2DGradients, error) {
		t.Fatal("canceled backward reached provider")
		return Conv2DGradients{}, nil
	})
	if got, err := conv.BackwardWithExecutor(beforeBackward, b, input, upstream); !reflect.DeepEqual(got, Conv2DGradients{}) || !errors.Is(err, context.Canceled) {
		t.Fatalf("backward preparation cancellation = %+v, %v", got, err)
	}
}
