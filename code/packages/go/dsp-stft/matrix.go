package dspstft

import (
	"math"
	"strconv"
)

// RealMatrix represents a row-major [Rows, Cols] real spectrogram or
// filterbank matrix.
type RealMatrix struct {
	Rows int
	Cols int
	Data []float32
}

// NewRealMatrix validates dimensions, finiteness, and defensive bounds before
// returning a newly copied RealMatrix.
func NewRealMatrix(rows, cols int, data []float32) (*RealMatrix, error) {
	if rows <= 0 || cols <= 0 {
		return nil, newStftError(ErrKindInvalidParam, "matrix dimensions must be > 0")
	}
	total, ok := checkedMul(rows, cols)
	if !ok || total > MaxSamples {
		return nil, newStftError(ErrKindInvalidParam, "matrix size exceeds MaxSamples")
	}
	if len(data) != total {
		return nil, newStftError(ErrKindInvalidParam, "matrix data length does not match rows*cols")
	}
	buf := make([]float32, total)
	for i, v := range data {
		if !isFinite32(v) {
			return nil, newStftError(ErrKindInvalidParam, "matrix contains non-finite float")
		}
		buf[i] = sanitizeFloat32(v)
	}
	return &RealMatrix{Rows: rows, Cols: cols, Data: buf}, nil
}

// At returns the element at (row, col), or (0, false) if out of bounds.
func (m *RealMatrix) At(row, col int) (float32, bool) {
	if m == nil || m.Rows <= 0 || m.Cols <= 0 || row < 0 || row >= m.Rows || col < 0 || col >= m.Cols {
		return 0, false
	}
	base, ok := checkedMul(row, m.Cols)
	if !ok || col > math.MaxInt-base {
		return 0, false
	}
	idx := base + col
	if idx < 0 || idx >= len(m.Data) {
		return 0, false
	}
	return m.Data[idx], true
}

// Row returns a copy of row r, or (nil, false) if r is out of bounds.
func (m *RealMatrix) Row(row int) ([]float32, bool) {
	if m == nil || m.Rows <= 0 || m.Cols <= 0 || row < 0 || row >= m.Rows {
		return nil, false
	}
	start, ok := checkedMul(row, m.Cols)
	if !ok || m.Cols > math.MaxInt-start {
		return nil, false
	}
	end := start + m.Cols
	if start < 0 || end < start || end > len(m.Data) {
		return nil, false
	}
	out := make([]float32, m.Cols)
	copy(out, m.Data[start:end])
	return out, true
}

// ComplexMatrix represents a row-major [Frames, Bins, 2] interleaved [re, im]
// STFT spectrum matrix.
type ComplexMatrix struct {
	Frames int
	Bins   int
	Data   []float32
}

// StftMatrix computes the STFT of signal and wraps the result in a
// structured ComplexMatrix.
func StftMatrix(signal []float32, nFFT, hopLength uint32, window WindowType) (*ComplexMatrix, error) {
	spec, err := Stft(signal, nFFT, hopLength, window)
	if err != nil {
		return nil, err
	}
	bins := int(nFFT)/2 + 1
	frames := len(spec) / (bins * 2)
	return &ComplexMatrix{Frames: frames, Bins: bins, Data: spec}, nil
}

// At returns the complex bin (re, im) at (frame, bin), or (0, 0, false) if out
// of bounds.
func (m *ComplexMatrix) At(frame, bin int) (float32, float32, bool) {
	if m == nil || m.Frames <= 0 || m.Bins <= 0 || frame < 0 || frame >= m.Frames || bin < 0 || bin >= m.Bins {
		return 0, 0, false
	}
	base, ok := checkedMul(frame, m.Bins)
	if !ok || bin > math.MaxInt-base {
		return 0, 0, false
	}
	elem := base + bin
	idx, ok := checkedMul(elem, 2)
	if !ok || idx < 0 || idx > math.MaxInt-1 || idx+1 >= len(m.Data) {
		return 0, 0, false
	}
	return m.Data[idx], m.Data[idx+1], true
}

// Powers collapses m into a [Frames, Bins] real power matrix |X|^2.
func (m *ComplexMatrix) Powers() (*RealMatrix, error) {
	if m == nil || m.Frames <= 0 || m.Bins <= 0 {
		return nil, newStftError(ErrKindInvalidSpectrogram, "complex matrix is empty")
	}
	total, ok := checkedMul(m.Frames, m.Bins)
	if !ok || total > MaxSamples {
		return nil, newStftError(ErrKindInvalidParam, "power matrix size exceeds MaxSamples")
	}
	if len(m.Data) != total*2 {
		return nil, newStftError(ErrKindInvalidSpectrogram, "complex matrix backing length mismatch")
	}
	out := make([]float32, total)
	for i := 0; i < total; i++ {
		re := m.Data[2*i]
		im := m.Data[2*i+1]
		p := re*re + im*im
		if !isFinite32(p) {
			return nil, newStftError(ErrKindInvalidParam, "power bin overflowed")
		}
		out[i] = sanitizeFloat32(p)
	}
	return &RealMatrix{Rows: m.Frames, Cols: m.Bins, Data: out}, nil
}

// Magnitudes collapses m into a [Frames, Bins] real magnitude matrix |X|.
func (m *ComplexMatrix) Magnitudes() (*RealMatrix, error) {
	pow, err := m.Powers()
	if err != nil {
		return nil, err
	}
	for i, p := range pow.Data {
		pow.Data[i] = sanitizeFloat32(float32(math.Sqrt(float64(p))))
	}
	return pow, nil
}

// GraphOpKind identifies the lowered tensor operations emitted by BuildStftGraph.
type GraphOpKind uint8

const (
	OpSlice GraphOpKind = iota + 1
	OpMul
	OpWrapComplex
	OpRadix2FFT
	OpReshape
	OpConcat
)

// GraphNode records one lowered tensor operation in a self-contained STFT plan.
type GraphNode struct {
	Op    GraphOpKind
	Frame int
	Start int
	End   int
	Shape [3]int
}

// StftGraph describes the lowered, strictly iterative per-frame STFT graph
// for power-of-two nFFT >= 2, mirroring Rust dsp-stft Phase 6 without external
// graph-runtime dependencies.
type StftGraph struct {
	SignalLength uint32
	NFFT         uint32
	HopLength    uint32
	Window       WindowType
	NumFrames    int
	Bins         int
	Nodes        []GraphNode
	windowData   []float32
}

// BuildStftGraph validates parameters (including power-of-two nFFT >= 2 and
// the Phase 6 op-product cap numFrames * nFFT <= 1<<24) and returns the
// lowered StftGraph descriptor.
func BuildStftGraph(signalLength, nFFT, hopLength uint32, window WindowType) (*StftGraph, error) {
	if signalLength == 0 {
		return nil, newStftError(ErrKindEmptySignal, "")
	}
	if uint64(signalLength) > uint64(MaxSamples) {
		return nil, newStftError(ErrKindInvalidParam, "signal_length exceeds MaxSamples")
	}
	if nFFT == 0 {
		return nil, newStftError(ErrKindInvalidParam, "n_fft must be > 0")
	}
	if uint64(nFFT) > uint64(MaxFFTLen) {
		return nil, newStftError(ErrKindInvalidParam, "n_fft exceeds MaxFFTLen")
	}
	if hopLength == 0 {
		return nil, newStftError(ErrKindInvalidParam, "hop_length must be > 0")
	}
	if !window.IsValid() {
		return nil, newStftError(ErrKindInvalidParam, "unknown window type "+strconv.Itoa(int(window)))
	}
	nf := int(nFFT)
	if nf < 2 || !isPowerOfTwo(nf) {
		return nil, newStftError(ErrKindInvalidParam, "graph STFT requires n_fft to be a power of 2 >= 2")
	}
	if signalLength < nFFT {
		return nil, newStftError(ErrKindSignalTooShort, "signal_length < n_fft (strict-mode framing)")
	}

	numFrames := 1 + int((signalLength-nFFT)/hopLength)
	if numFrames > MaxFrames {
		return nil, newStftError(ErrKindInvalidParam, "num_frames exceeds MaxFrames")
	}
	bins := nf/2 + 1
	frameFloats, ok := checkedMul(bins, 2)
	if !ok {
		return nil, newStftError(ErrKindInvalidParam, "output length overflow")
	}
	outLen, ok := checkedMul(numFrames, frameFloats)
	if !ok || outLen > MaxSamples {
		return nil, newStftError(ErrKindInvalidParam, "output length exceeds MaxSamples")
	}

	const maxFrameOpProduct uint64 = 1 << 24
	if uint64(numFrames)*uint64(nFFT) > maxFrameOpProduct {
		return nil, newStftError(ErrKindInvalidParam, "graph would exceed op cap num_frames * n_fft <= 2^24")
	}

	nodes := make([]GraphNode, 0, numFrames*5+1)
	hop := int(hopLength)
	for m := 0; m < numFrames; m++ {
		start := m * hop
		end := start + nf
		nodes = append(nodes,
			GraphNode{Op: OpSlice, Frame: m, Start: start, End: end, Shape: [3]int{nf, 0, 0}},
			GraphNode{Op: OpMul, Frame: m, Shape: [3]int{nf, 0, 0}},
			GraphNode{Op: OpWrapComplex, Frame: m, Shape: [3]int{nf, 2, 0}},
			GraphNode{Op: OpRadix2FFT, Frame: m, Shape: [3]int{nf, 2, 0}},
			GraphNode{Op: OpSlice, Frame: m, Start: 0, End: bins, Shape: [3]int{bins, 2, 0}},
			GraphNode{Op: OpReshape, Frame: m, Shape: [3]int{1, bins, 2}},
		)
	}
	nodes = append(nodes, GraphNode{Op: OpConcat, Shape: [3]int{numFrames, bins, 2}})

	return &StftGraph{
		SignalLength: signalLength,
		NFFT:         nFFT,
		HopLength:    hopLength,
		Window:       window,
		NumFrames:    numFrames,
		Bins:         bins,
		Nodes:        nodes,
		windowData:   buildWindow(window, nf),
	}, nil
}

// StftViaRuntime builds and executes the lowered StftGraph over signal,
// returning results numerically matching Stft for power-of-two nFFT >= 2.
func StftViaRuntime(signal []float32, nFFT, hopLength uint32, window WindowType) ([]float32, error) {
	if len(signal) == 0 {
		return nil, newStftError(ErrKindEmptySignal, "")
	}
	if len(signal) > MaxSamples {
		return nil, newStftError(ErrKindInvalidParam, "signal length exceeds MaxSamples")
	}
	for _, x := range signal {
		if !isFinite32(x) {
			return nil, newStftError(ErrKindInvalidParam, "signal contains non-finite float")
		}
	}

	g, err := BuildStftGraph(uint32(len(signal)), nFFT, hopLength, window)
	if err != nil {
		return nil, err
	}

	nf := int(g.NFFT)
	bins := g.Bins
	outLen := g.NumFrames * bins * 2
	out := make([]float32, 0, outLen)
	complexFrame := make([]float32, nf*2)
	hop := int(g.HopLength)

	for m := 0; m < g.NumFrames; m++ {
		frameStart := m * hop
		for k := 0; k < nf; k++ {
			complexFrame[2*k] = signal[frameStart+k] * g.windowData[k]
			complexFrame[2*k+1] = 0
		}
		spec, err := fftScalar(complexFrame, true)
		if err != nil {
			return nil, err
		}
		out = append(out, spec[:bins*2]...)
	}
	return out, nil
}
