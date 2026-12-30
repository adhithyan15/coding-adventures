package neuralframework_test

import (
	"errors"
	"math"
	"reflect"
	"testing"

	nn "github.com/adhithyan15/coding-adventures/code/packages/go/neural-framework"
)

func TestConv2DHandOverlap(t *testing.T) {
	conv, err := nn.NewConv2D(nn.Conv2DShape{
		Batch: 1, InputHeight: 3, InputWidth: 3, InputChannels: 1,
		KernelHeight: 2, KernelWidth: 2, OutputChannels: 1,
		StrideHeight: 1, StrideWidth: 1,
	}, []float64{1, 2, 3, 4}, []float64{0})
	if err != nil {
		t.Fatal(err)
	}
	if conv.OutputShape() != [4]int{1, 2, 2, 1} {
		t.Fatalf("shape = %v", conv.OutputShape())
	}
	x := []float64{1, 2, 3, 4, 5, 6, 7, 8, 9}
	y, err := conv.Forward(x)
	if err != nil || !reflect.DeepEqual(y, []float64{37, 47, 67, 77}) {
		t.Fatalf("forward = %v, %v", y, err)
	}
	g, err := conv.Backward(x, []float64{1, -2, 3, -4})
	want := nn.Conv2DGradients{
		Input:  []float64{1, 0, -4, 6, 0, -16, 9, 0, -16},
		Kernel: []float64{-11, -13, -17, -19},
		Bias:   []float64{-2},
	}
	if err != nil || !reflect.DeepEqual(g, want) {
		t.Fatalf("backward = %+v, %v", g, err)
	}
}

func TestConv2DAsymmetricBatchChannelsAndStrides(t *testing.T) {
	shape := nn.Conv2DShape{
		Batch: 2, InputHeight: 5, InputWidth: 5, InputChannels: 2,
		KernelHeight: 2, KernelWidth: 3, OutputChannels: 3, StrideHeight: 2, StrideWidth: 1,
	}
	input, kernel := make([]float64, 100), make([]float64, 36)
	for i := range input {
		input[i] = float64(i*13%17 - 8)
	}
	for i := range kernel {
		kernel[i] = float64(i*7%11 - 5)
	}
	layer, err := nn.NewConv2D(shape, kernel, []float64{-2, 0, 3})
	if err != nil {
		t.Fatal(err)
	}
	want := []float64{
		21, 0, 2, 10, -33, 35, 67, -66, 0, 13, -75, -8, -15, -6, 59, 8, -5, -61,
		-50, -26, -23, -44, 77, 78, 13, -75, -8, 10, -33, 35, 67, -66, 0, 22, 54, -1,
	}
	output, err := layer.Forward(input)
	if err != nil || layer.OutputShape() != [4]int{2, 2, 3, 3} || !reflect.DeepEqual(output, want) {
		t.Fatalf("asymmetric output = %v, %v (shape %v)", output, err, layer.OutputShape())
	}
	upstream := make([]float64, len(output))
	for i := range upstream {
		upstream[i] = float64(1 + i%4)
	}
	gradient, err := layer.Backward(input, upstream)
	if err != nil {
		t.Fatal(err)
	}
	for _, tail := range [][]float64{gradient.Input[40:50], gradient.Input[90:100]} {
		for _, value := range tail {
			if math.Float64bits(value) != 0 {
				t.Fatalf("trailing unvisited row received dX=%v", tail)
			}
		}
	}
	// Each batch contributes to the same kernel and bias while input
	// derivatives occupy separate image storage.
	shape.Batch = 1
	one, err := nn.NewConv2D(shape, kernel, []float64{-2, 0, 3})
	if err != nil {
		t.Fatal(err)
	}
	first, err := one.Backward(input[:50], upstream[:18])
	if err != nil {
		t.Fatal(err)
	}
	second, err := one.Backward(input[50:], upstream[18:])
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(gradient.Input[:50], first.Input) || !reflect.DeepEqual(gradient.Input[50:], second.Input) {
		t.Fatal("input derivatives crossed batch rows")
	}
	for i := range gradient.Kernel {
		if gradient.Kernel[i] != first.Kernel[i]+second.Kernel[i] {
			t.Fatalf("shared kernel coordinate %d omitted a batch contribution", i)
		}
	}
	for i := range gradient.Bias {
		if gradient.Bias[i] != first.Bias[i]+second.Bias[i] {
			t.Fatalf("shared bias coordinate %d omitted a batch contribution", i)
		}
	}
}

func conv2DTestShape() nn.Conv2DShape {
	return nn.Conv2DShape{
		Batch: 1, InputHeight: 1, InputWidth: 2, InputChannels: 1,
		KernelHeight: 1, KernelWidth: 1, OutputChannels: 1,
		StrideHeight: 1, StrideWidth: 1,
	}
}

func requireConv2DRefusal(t testing.TB, gradient nn.Conv2DGradients, err error) {
	t.Helper()
	if !errors.Is(err, nn.ErrConv2D) || gradient.Input != nil || gradient.Kernel != nil || gradient.Bias != nil {
		t.Fatalf("unclean refusal: %+v, %v", gradient, err)
	}
}

func TestConv2DOwnershipAndRetry(t *testing.T) {
	kernel, bias := []float64{2}, []float64{3}
	layer, err := nn.NewConv2D(conv2DTestShape(), kernel, bias)
	if err != nil {
		t.Fatal(err)
	}
	kernel[0], bias[0] = -4, -6
	ownedKernel, ownedBias := layer.Parameters()
	ownedKernel[0], ownedBias[0] = 100, 999
	input, upstream := []float64{4, 5}, []float64{6, 7}
	output, err := layer.Forward(input)
	if err != nil || !reflect.DeepEqual(output, []float64{11, 13}) {
		t.Fatalf("wrong detached forward %v, %v", output, err)
	}
	output[0] = 71
	adjoint, err := layer.Backward(input, upstream)
	if err != nil {
		t.Fatal(err)
	}
	adjoint.Input[0], adjoint.Kernel[0], adjoint.Bias[0] = 72, 73, 74
	if !reflect.DeepEqual(input, []float64{4, 5}) || !reflect.DeepEqual(upstream, []float64{6, 7}) {
		t.Fatal("caller data changed")
	}
	for _, args := range [][2][]float64{
		{input[:1], upstream},
		{input, upstream[:1]},
		{[]float64{4, math.NaN()}, upstream},
		{input, []float64{6, math.Inf(1)}},
	} {
		adjoint, err := layer.Backward(args[0], args[1])
		requireConv2DRefusal(t, adjoint, err)
	}
	for _, wrong := range [][]float64{{4}, {4, math.Inf(1)}} {
		if output, err := layer.Forward(wrong); output != nil || !errors.Is(err, nn.ErrConv2D) {
			t.Fatalf("wrong input returned %v, %v", output, err)
		}
	}
	adjoint, err = layer.Backward(input, upstream)
	if err != nil || !reflect.DeepEqual(adjoint, nn.Conv2DGradients{
		Input: []float64{12, 14}, Kernel: []float64{59}, Bias: []float64{13},
	}) {
		t.Fatalf("wrong gradient after retry: %+v, %v", adjoint, err)
	}
	output, err = layer.Forward(input)
	if err != nil || !reflect.DeepEqual(output, []float64{11, 13}) {
		t.Fatalf("wrong forward after retry %v, %v", output, err)
	}
	for _, layer := range []*nn.Conv2D{nil, {}} {
		if layer.OutputShape() != [4]int{} {
			t.Fatal("an uninitialized block returned a shape")
		}
		if kernel, bias := layer.Parameters(); kernel != nil || bias != nil {
			t.Fatal("an uninitialized block returned parameter slices")
		}
		if output, err := layer.Forward(nil); output != nil || !errors.Is(err, nn.ErrConv2D) {
			t.Fatalf("uninitialized forward accepted: %v, %v", output, err)
		}
		gradient, err := layer.Backward(nil, nil)
		requireConv2DRefusal(t, gradient, err)
	}
}

func TestConv2DGeometryAndTapBounds(t *testing.T) {
	for _, adjust := range []func(*nn.Conv2DShape){
		func(s *nn.Conv2DShape) { s.Batch = 257 },
		func(s *nn.Conv2DShape) { s.InputHeight = 0 },
		func(s *nn.Conv2DShape) { s.InputWidth = 17 },
		func(s *nn.Conv2DShape) { s.InputChannels = 9 },
		func(s *nn.Conv2DShape) { s.KernelHeight = 2 },
		func(s *nn.Conv2DShape) { s.KernelWidth = -1 },
		func(s *nn.Conv2DShape) { s.KernelWidth = 6 },
		func(s *nn.Conv2DShape) { s.OutputChannels = 9 },
		func(s *nn.Conv2DShape) { s.StrideHeight = 0 },
		func(s *nn.Conv2DShape) { s.StrideWidth = 3 },
	} {
		shape := conv2DTestShape()
		adjust(&shape)
		if block, err := nn.NewConv2D(shape, []float64{0}, []float64{0}); block != nil || !errors.Is(err, nn.ErrConv2D) {
			t.Fatalf("invalid geometry accepted %+v: %v", shape, err)
		}
	}
	for _, rows := range [][2][]float64{
		{nil, {0}}, {{0}, nil}, {{0, 0}, {0}}, {{0}, {0, 0}},
		{{math.Inf(-1)}, {0}}, {{0}, {math.NaN()}},
	} {
		if block, err := nn.NewConv2D(conv2DTestShape(), rows[0], rows[1]); block != nil || !errors.Is(err, nn.ErrConv2D) {
			t.Fatalf("invalid parameters accepted %v: %v", rows, err)
		}
	}
	limit := nn.Conv2DShape{
		Batch: 256, InputHeight: 16, InputWidth: 16, InputChannels: 8, KernelHeight: 1,
		KernelWidth: 1, OutputChannels: 8, StrideHeight: 1, StrideWidth: 1,
	}
	exact, err := nn.NewConv2D(limit, make([]float64, 64), make([]float64, 8))
	if err != nil || exact.OutputShape() != [4]int{256, 16, 16, 8} {
		t.Fatalf("exact 4,194,304-tap limit should fit: %v", err)
	}
	limit.KernelWidth = 2
	if block, err := nn.NewConv2D(limit, make([]float64, 128), make([]float64, 8)); block != nil || !errors.Is(err, nn.ErrConv2D) {
		t.Fatalf("over-budget block accepted: %v", err)
	}
}

func TestConv2DArithmeticOrderAndFiniteFailures(t *testing.T) {
	tiny := math.Ldexp(1, -27)
	shape := conv2DTestShape()
	shape.KernelWidth = 2
	for _, test := range []struct {
		input, kernel, bias []float64
		want                float64
	}{
		{[]float64{1, 1 + tiny}, []float64{-1, 1 - tiny}, []float64{tiny * tiny}, tiny * tiny},
		{[]float64{1, 1}, []float64{math.MaxFloat64, -math.MaxFloat64}, []float64{math.MaxFloat64}, math.MaxFloat64},
	} {
		layer, err := nn.NewConv2D(shape, test.kernel, test.bias)
		if err != nil {
			t.Fatal(err)
		}
		output, err := layer.Forward(test.input)
		if err != nil || !reflect.DeepEqual(output, []float64{test.want}) {
			t.Fatalf("binary64 order %v, want %v: %v", output, test.want, err)
		}
	}
	point := conv2DTestShape()
	point.InputWidth = 1
	point.OutputChannels = 2
	layer, err := nn.NewConv2D(point, []float64{-1, 1 - tiny}, []float64{0, 0})
	if err != nil {
		t.Fatal(err)
	}
	adjoint, err := layer.Backward([]float64{0}, []float64{1, 1 + tiny})
	if err != nil || math.Float64bits(adjoint.Input[0]) != 0 {
		t.Fatalf("dX was fused: %+v, %v", adjoint, err)
	}

	max := math.MaxFloat64
	for _, test := range []struct {
		shape               nn.Conv2DShape
		input, kernel, bias []float64
	}{
		{conv2DTestShape(), []float64{0, 2}, []float64{max}, []float64{0}},
		{conv2DTestShape(), []float64{0, 1}, []float64{max}, []float64{max}},
		{shape, []float64{1, 1}, []float64{max, max}, []float64{0}},
	} {
		layer, err := nn.NewConv2D(test.shape, test.kernel, test.bias)
		if err != nil {
			t.Fatal(err)
		}
		if output, err := layer.Forward(test.input); output != nil || !errors.Is(err, nn.ErrConv2D) {
			t.Fatalf("nonfinite forward accepted: %v, %v", output, err)
		}
	}
	for _, test := range []struct {
		name                    string
		shape                   nn.Conv2DShape
		input, kernel, upstream []float64
	}{
		{"dX product", conv2DTestShape(), []float64{0, 0}, []float64{max}, []float64{0, 2}},
		{"dK product", conv2DTestShape(), []float64{0, max}, []float64{0}, []float64{0, 2}},
		{"dBias sum", conv2DTestShape(), []float64{0, 0}, []float64{0}, []float64{max, max}},
		{"dX sum", point, []float64{0}, []float64{1, 1}, []float64{max, max}},
		{"dK sum", conv2DTestShape(), []float64{max, max}, []float64{0}, []float64{1, 1}},
	} {
		t.Run(test.name, func(t *testing.T) {
			layer, err := nn.NewConv2D(test.shape, test.kernel, make([]float64, test.shape.OutputChannels))
			if err != nil {
				t.Fatal(err)
			}
			gradient, err := layer.Backward(test.input, test.upstream)
			requireConv2DRefusal(t, gradient, err)
			if _, err := layer.Backward(test.input, make([]float64, len(test.upstream))); err != nil {
				t.Fatalf("zero-gradient retry failed: %v", err)
			}
		})
	}
}
