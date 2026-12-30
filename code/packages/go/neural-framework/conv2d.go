package neuralframework

import "errors"

const (
	maxConv2DBatch      = 256
	maxConv2DImageSide  = 16
	maxConv2DKernelSide = 5
	maxConv2DChannels   = 8
	maxConv2DTaps       = 1 << 22
)

// ErrConv2D identifies invalid geometry, incompatible rows, a work-limit
// violation, or a nonfinite value in a valid Conv2D calculation.
var ErrConv2D = errors.New("valid Conv2D requires bounded geometry and finite arithmetic")

// Conv2DShape defines the NHWC image and its independently strided kernel.
type Conv2DShape struct {
	Batch, InputHeight, InputWidth, InputChannels int
	KernelHeight, KernelWidth, OutputChannels     int
	StrideHeight, StrideWidth                     int
}

// Conv2D is an immutable affine spatial block. Input and output are flat
// NHWC slices and the kernel is in [KH, KW, Cin, Cout] order.
type Conv2D struct {
	shape  Conv2DShape
	output [4]int
	kernel []float64
	bias   []float64
}

// Conv2DGradients holds detached derivatives with respect to the input,
// kernel, and bias in their original layouts.
type Conv2DGradients struct {
	Input, Kernel, Bias []float64
}

func conv2DWithin(value, limit int) bool {
	return value >= 1 && value <= limit
}

func finiteConv2DValues(values []float64) bool {
	for _, value := range values {
		if !finite(value) {
			return false
		}
	}
	return true
}

// NewConv2D validates geometry and the direct tap budget before copying
// the kernel and bias. Only full windows inside the image are evaluated.
func NewConv2D(shape Conv2DShape, kernel, bias []float64) (*Conv2D, error) {
	if !conv2DWithin(shape.Batch, maxConv2DBatch) ||
		!conv2DWithin(shape.InputHeight, maxConv2DImageSide) || !conv2DWithin(shape.InputWidth, maxConv2DImageSide) ||
		!conv2DWithin(shape.KernelHeight, maxConv2DKernelSide) || !conv2DWithin(shape.KernelWidth, maxConv2DKernelSide) ||
		shape.KernelHeight > shape.InputHeight || shape.KernelWidth > shape.InputWidth ||
		!conv2DWithin(shape.InputChannels, maxConv2DChannels) || !conv2DWithin(shape.OutputChannels, maxConv2DChannels) ||
		!conv2DWithin(shape.StrideHeight, 2) || !conv2DWithin(shape.StrideWidth, 2) {
		return nil, ErrConv2D
	}
	height := 1 + (shape.InputHeight-shape.KernelHeight)/shape.StrideHeight
	width := 1 + (shape.InputWidth-shape.KernelWidth)/shape.StrideWidth
	// Individual shape limits keep these products within int on 32-bit Go.
	taps := shape.KernelHeight * shape.KernelWidth * shape.InputChannels
	outputElements := shape.Batch * height * width * shape.OutputChannels
	if outputElements > maxConv2DTaps/taps || len(kernel) != taps*shape.OutputChannels ||
		len(bias) != shape.OutputChannels || !finiteConv2DValues(kernel) || !finiteConv2DValues(bias) {
		return nil, ErrConv2D
	}
	return &Conv2D{
		shape:  shape,
		output: [4]int{shape.Batch, height, width, shape.OutputChannels},
		kernel: append([]float64(nil), kernel...),
		bias:   append([]float64(nil), bias...),
	}, nil
}

// OutputShape returns the NHWC dimensions. An uninitialized block returns
// the zero shape.
func (conv *Conv2D) OutputShape() [4]int {
	if conv == nil {
		return [4]int{}
	}
	return conv.output
}

// Parameters returns detached copies of the kernel and bias.
func (conv *Conv2D) Parameters() (kernel, bias []float64) {
	if conv == nil {
		return nil, nil
	}
	return append([]float64(nil), conv.kernel...), append([]float64(nil), conv.bias...)
}

func (conv *Conv2D) validInputShape(input []float64) bool {
	if conv == nil || conv.output[0] == 0 {
		return false
	}
	s := conv.shape
	return len(input) == s.Batch*s.InputHeight*s.InputWidth*s.InputChannels
}

func (conv *Conv2D) outputElements() int {
	d := conv.output
	return d[0] * d[1] * d[2] * d[3]
}

// Separate the channel and the image coordinate, then map the image
// coordinate to its first strided input pixel.
func (conv *Conv2D) windowStart(outputIndex int) (start, channel int) {
	s := conv.shape
	channel = outputIndex % s.OutputChannels
	pixel := outputIndex / s.OutputChannels
	x := pixel % conv.output[2]
	batchRow := pixel / conv.output[2]
	y := batchRow % conv.output[1]
	batch := batchRow / conv.output[1]
	start = ((batch*s.InputHeight+y*s.StrideHeight)*s.InputWidth + x*s.StrideWidth) * s.InputChannels
	return start, channel
}

func conv2DAddProduct(total, a, b float64) (float64, bool) {
	product := float64(a * b)
	next := float64(total + product)
	return next, finite(product) && finite(next)
}

// Forward evaluates the flat NHWC feature map before activation or pooling.
func (conv *Conv2D) Forward(input []float64) ([]float64, error) {
	if !conv.validInputShape(input) || !finiteConv2DValues(input) {
		return nil, ErrConv2D
	}
	s := conv.shape
	output := make([]float64, conv.outputElements())
	inputPitch, tapWidth := s.InputWidth*s.InputChannels, s.KernelWidth*s.InputChannels
	for index := range output {
		start, channel := conv.windowStart(index)
		var total float64
		for row := 0; row < s.KernelHeight; row++ {
			inputRow := start + row*inputPitch
			kernelRow := row * tapWidth * s.OutputChannels
			for tap := 0; tap < tapWidth; tap++ {
				weight := conv.kernel[kernelRow+tap*s.OutputChannels+channel]
				var ok bool
				total, ok = conv2DAddProduct(total, input[inputRow+tap], weight)
				if !ok {
					return nil, ErrConv2D
				}
			}
		}
		output[index] = float64(total + conv.bias[channel])
		if !finite(output[index]) {
			return nil, ErrConv2D
		}
	}
	return output, nil
}

// Backward scatters each owned output adjoint through its input window and
// adds every contribution to the shared kernel and bias adjoints.
func (conv *Conv2D) Backward(input, upstream []float64) (Conv2DGradients, error) {
	if !conv.validInputShape(input) || len(upstream) != conv.outputElements() ||
		!finiteConv2DValues(input) || !finiteConv2DValues(upstream) {
		return Conv2DGradients{}, ErrConv2D
	}
	s := conv.shape
	gradient := Conv2DGradients{
		Input:  make([]float64, len(input)),
		Kernel: make([]float64, len(conv.kernel)),
		Bias:   make([]float64, len(conv.bias)),
	}
	inputPitch, tapWidth := s.InputWidth*s.InputChannels, s.KernelWidth*s.InputChannels
	for index, derivative := range upstream {
		start, channel := conv.windowStart(index)
		gradient.Bias[channel] = float64(gradient.Bias[channel] + derivative)
		if !finite(gradient.Bias[channel]) {
			return Conv2DGradients{}, ErrConv2D
		}
		for row := 0; row < s.KernelHeight; row++ {
			inputRow := start + row*inputPitch
			kernelRow := row * tapWidth * s.OutputChannels
			for tap := 0; tap < tapWidth; tap++ {
				in := inputRow + tap
				k := kernelRow + tap*s.OutputChannels + channel
				dInput, inputOK := conv2DAddProduct(gradient.Input[in], derivative, conv.kernel[k])
				dKernel, kernelOK := conv2DAddProduct(gradient.Kernel[k], derivative, input[in])
				if !inputOK || !kernelOK {
					return Conv2DGradients{}, ErrConv2D
				}
				gradient.Input[in], gradient.Kernel[k] = dInput, dKernel
			}
		}
	}
	return gradient, nil
}
