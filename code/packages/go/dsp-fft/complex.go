package dspfft

import (
	"math"
)

// ComplexTensor stores a sequence of N complex float32 values using the DSP00
// interleaved layout: [re_0, im_0, re_1, im_1, ..., re_{N-1}, im_{N-1}].
//
// Its internal slice is unexported and every constructor and accessor copies
// caller boundaries so external mutations cannot violate length-parity or
// finiteness invariants.
type ComplexTensor struct {
	interleaved []float32
}

// NewComplexFromReal constructs a ComplexTensor from real samples, filling
// imaginary lanes with +0.0.  Rejects slices exceeding MaxSamples or
// containing NaN/Inf.
func NewComplexFromReal(real []float32) (ComplexTensor, error) {
	if len(real) > MaxSamples {
		return ComplexTensor{}, errInvalidf("real slice length %d exceeds MaxSamples (%d)", len(real), MaxSamples)
	}
	capLen, ok := checkedMul(len(real), 2)
	if !ok {
		return ComplexTensor{}, errInvalid("interleaved buffer length overflow")
	}
	buf := make([]float32, capLen)
	for i, x := range real {
		clean, err := flushDenormal32(x)
		if err != nil {
			return ComplexTensor{}, err
		}
		buf[2*i] = clean
		buf[2*i+1] = 0
	}
	return ComplexTensor{interleaved: buf}, nil
}

// NewComplexFromRealImag pairs equal-length real and imaginary slices into a
// ComplexTensor.
func NewComplexFromRealImag(real, imag []float32) (ComplexTensor, error) {
	if len(real) != len(imag) {
		return ComplexTensor{}, errInvalidf("real array has %d elements, imag has %d; must match", len(real), len(imag))
	}
	if len(real) > MaxSamples {
		return ComplexTensor{}, errInvalidf("array length %d exceeds MaxSamples (%d)", len(real), MaxSamples)
	}
	capLen, ok := checkedMul(len(real), 2)
	if !ok {
		return ComplexTensor{}, errInvalid("interleaved buffer length overflow")
	}
	buf := make([]float32, capLen)
	for i := range real {
		rClean, err := flushDenormal32(real[i])
		if err != nil {
			return ComplexTensor{}, err
		}
		iClean, err := flushDenormal32(imag[i])
		if err != nil {
			return ComplexTensor{}, err
		}
		buf[2*i] = rClean
		buf[2*i+1] = iClean
	}
	return ComplexTensor{interleaved: buf}, nil
}

// NewComplexFromInterleaved constructs a ComplexTensor from an even-length
// interleaved [re, im, ...] slice, copying and validating finiteness and bounds.
func NewComplexFromInterleaved(data []float32) (ComplexTensor, error) {
	if len(data)%2 != 0 {
		return ComplexTensor{}, errInvalidf("interleaved buffer has odd length %d; must be even", len(data))
	}
	n := len(data) / 2
	if n > MaxSamples {
		return ComplexTensor{}, errInvalidf("interleaved element count %d exceeds MaxSamples (%d)", n, MaxSamples)
	}
	buf := make([]float32, len(data))
	copy(buf, data)
	if err := sanitizeSlice(buf); err != nil {
		return ComplexTensor{}, err
	}
	return ComplexTensor{interleaved: buf}, nil
}

// Len returns the number of complex elements (half the interleaved length).
func (c ComplexTensor) Len() int {
	return len(c.interleaved) / 2
}

// IsEmpty reports whether the tensor contains zero complex elements.
func (c ComplexTensor) IsEmpty() bool {
	return len(c.interleaved) == 0
}

// AsInterleaved returns a defensive copy of the interleaved [re, im, ...] data.
func (c ComplexTensor) AsInterleaved() []float32 {
	out := make([]float32, len(c.interleaved))
	copy(out, c.interleaved)
	return out
}

// Real extracts the real components [re_0, ..., re_{N-1}].
func (c ComplexTensor) Real() []float32 {
	n := c.Len()
	out := make([]float32, n)
	for i := 0; i < n; i++ {
		out[i] = c.interleaved[2*i]
	}
	return out
}

// Imag extracts the imaginary components [im_0, ..., im_{N-1}].
func (c ComplexTensor) Imag() []float32 {
	n := c.Len()
	out := make([]float32, n)
	for i := 0; i < n; i++ {
		out[i] = c.interleaved[2*i+1]
	}
	return out
}

// Magnitude computes element-wise hypot(re, im) without intermediate overflow,
// clamping magnitudes above math.MaxFloat32 to math.MaxFloat32 and flushing
// denormals / -0.0 to +0.0.
func (c ComplexTensor) Magnitude() []float32 {
	n := c.Len()
	out := make([]float32, n)
	for i := 0; i < n; i++ {
		mag64 := math.Hypot(float64(c.interleaved[2*i]), float64(c.interleaved[2*i+1]))
		if math.IsNaN(mag64) {
			out[i] = 0
			continue
		}
		if mag64 > math.MaxFloat32 {
			out[i] = math.MaxFloat32
			continue
		}
		m := float32(mag64)
		if m == 0 || math.Abs(float64(m)) < DenormalThreshold {
			m = 0
		}
		out[i] = m
	}
	return out
}

// Phase computes element-wise atan2(im, re) in radians.
func (c ComplexTensor) Phase() []float32 {
	n := c.Len()
	out := make([]float32, n)
	for i := 0; i < n; i++ {
		p := float32(math.Atan2(float64(c.interleaved[2*i+1]), float64(c.interleaved[2*i])))
		if p == 0 || math.Abs(float64(p)) < DenormalThreshold {
			p = 0
		}
		out[i] = p
	}
	return out
}

// Conjugate returns a new ComplexTensor with negated imaginary components.
func (c ComplexTensor) Conjugate() ComplexTensor {
	buf := make([]float32, len(c.interleaved))
	copy(buf, c.interleaved)
	for i := 1; i < len(buf); i += 2 {
		if buf[i] != 0 {
			buf[i] = -buf[i]
		}
	}
	return ComplexTensor{interleaved: buf}
}

// MatrixShape returns the DSP00 MatrixIR shape [Len, 2].
func (c ComplexTensor) MatrixShape() [2]uint32 {
	return [2]uint32{uint32(c.Len()), 2}
}

// Equal reports whether c and other have identical lengths and element values.
func (c ComplexTensor) Equal(other ComplexTensor) bool {
	if len(c.interleaved) != len(other.interleaved) {
		return false
	}
	for i := range c.interleaved {
		if c.interleaved[i] != other.interleaved[i] {
			return false
		}
	}
	return true
}
