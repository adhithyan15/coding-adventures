package dawmixer

import (
	"fmt"
	"math"
)

// AudioBlock is a bounded planar channel-major float64 audio buffer
// (samples[ch*frames + frame]) with 1 <= channels <= MaxChannels and
// 1 <= frames <= MaxBlockFrames.
type AudioBlock struct {
	channels     int
	frames       int
	sampleRateHz float64
	samples      []float64
}

// NewAudioBlock allocates a zero-initialized AudioBlock after validating bounds.
func NewAudioBlock(channels, frames int, sampleRateHz float64) (*AudioBlock, error) {
	total, err := CheckedSampleCount(channels, frames)
	if err != nil {
		return nil, err
	}
	sr, err := ValidateSampleRate(sampleRateHz)
	if err != nil {
		return nil, err
	}
	return &AudioBlock{
		channels:     channels,
		frames:       frames,
		sampleRateHz: sr,
		samples:      make([]float64, total),
	}, nil
}

// AudioBlockFromChannels constructs an AudioBlock from planar channel slices.
// Every channel must have equal non-zero frame length <= MaxBlockFrames and finite samples.
func AudioBlockFromChannels(sampleRateHz float64, channelData [][]float64) (*AudioBlock, error) {
	channels := len(channelData)
	frames := 0
	if channels > 0 {
		frames = len(channelData[0])
	}
	total, err := CheckedSampleCount(channels, frames)
	if err != nil {
		return nil, err
	}
	sr, err := ValidateSampleRate(sampleRateHz)
	if err != nil {
		return nil, err
	}

	for chIdx, ch := range channelData {
		if len(ch) != frames {
			return nil, &MixerError{
				Kind:     ErrDimensionMismatch,
				Expected: fmt.Sprintf("%d frames in channel %d", frames, chIdx),
				Got:      fmt.Sprintf("%d frames", len(ch)),
			}
		}
		for _, s := range ch {
			if _, err := ValidateFinite("sample", s); err != nil {
				return nil, err
			}
		}
	}

	samples := make([]float64, 0, total)
	for _, ch := range channelData {
		for _, s := range ch {
			samples = append(samples, flushDenormalUnchecked(s))
		}
	}
	return &AudioBlock{
		channels:     channels,
		frames:       frames,
		sampleRateHz: sr,
		samples:      samples,
	}, nil
}

// AudioBlockFromInterleavedF64 constructs an AudioBlock from interleaved float64 samples.
func AudioBlockFromInterleavedF64(channels, frames int, sampleRateHz float64, interleaved []float64) (*AudioBlock, error) {
	total, err := CheckedSampleCount(channels, frames)
	if err != nil {
		return nil, err
	}
	sr, err := ValidateSampleRate(sampleRateHz)
	if err != nil {
		return nil, err
	}
	if len(interleaved) != total {
		return nil, &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%d interleaved samples", total),
			Got:      fmt.Sprintf("%d samples", len(interleaved)),
		}
	}
	for _, s := range interleaved {
		if _, err := ValidateFinite("sample", s); err != nil {
			return nil, err
		}
	}

	samples := make([]float64, total)
	for f := 0; f < frames; f++ {
		base := f * channels
		for ch := 0; ch < channels; ch++ {
			samples[ch*frames+f] = flushDenormalUnchecked(interleaved[base+ch])
		}
	}
	return &AudioBlock{
		channels:     channels,
		frames:       frames,
		sampleRateHz: sr,
		samples:      samples,
	}, nil
}

// AudioBlockFromInterleavedF32 constructs an AudioBlock from interleaved float32 samples.
func AudioBlockFromInterleavedF32(channels, frames int, sampleRateHz float64, interleaved []float32) (*AudioBlock, error) {
	total, err := CheckedSampleCount(channels, frames)
	if err != nil {
		return nil, err
	}
	sr, err := ValidateSampleRate(sampleRateHz)
	if err != nil {
		return nil, err
	}
	if len(interleaved) != total {
		return nil, &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%d interleaved samples", total),
			Got:      fmt.Sprintf("%d samples", len(interleaved)),
		}
	}
	for _, s := range interleaved {
		if _, err := ValidateFinite("sample", float64(s)); err != nil {
			return nil, err
		}
	}

	samples := make([]float64, total)
	for f := 0; f < frames; f++ {
		base := f * channels
		for ch := 0; ch < channels; ch++ {
			samples[ch*frames+f] = flushDenormalUnchecked(float64(interleaved[base+ch]))
		}
	}
	return &AudioBlock{
		channels:     channels,
		frames:       frames,
		sampleRateHz: sr,
		samples:      samples,
	}, nil
}

// Clone returns a deep copy of the AudioBlock.
func (b *AudioBlock) Clone() *AudioBlock {
	if b == nil {
		return nil
	}
	cp := make([]float64, len(b.samples))
	copy(cp, b.samples)
	return &AudioBlock{
		channels:     b.channels,
		frames:       b.frames,
		sampleRateHz: b.sampleRateHz,
		samples:      cp,
	}
}

// Equal reports whether b and other have identical dimensions, sample rate, and samples.
func (b *AudioBlock) Equal(other *AudioBlock) bool {
	if b == nil || other == nil {
		return b == other
	}
	if b.channels != other.channels || b.frames != other.frames || b.sampleRateHz != other.sampleRateHz {
		return false
	}
	if len(b.samples) != len(other.samples) {
		return false
	}
	for i := range b.samples {
		if b.samples[i] != other.samples[i] {
			return false
		}
	}
	return true
}

// Channels returns the channel count.
func (b *AudioBlock) Channels() int {
	if b == nil {
		return 0
	}
	return b.channels
}

// Frames returns the frame count per channel.
func (b *AudioBlock) Frames() int {
	if b == nil {
		return 0
	}
	return b.frames
}

// SampleRateHz returns the sample rate in Hz.
func (b *AudioBlock) SampleRateHz() float64 {
	if b == nil {
		return 0.0
	}
	return b.sampleRateHz
}

// SampleCount returns the total sample count (channels * frames).
func (b *AudioBlock) SampleCount() int {
	if b == nil {
		return 0
	}
	return len(b.samples)
}

// Samples returns a read-only view of all planar channel-major samples.
func (b *AudioBlock) Samples() []float64 {
	if b == nil {
		return nil
	}
	return b.samples
}

// Clear zeros all samples in the block to +0.0.
func (b *AudioBlock) Clear() {
	if b == nil {
		return
	}
	for i := range b.samples {
		b.samples[i] = 0.0
	}
}

func (b *AudioBlock) validateInitialized(field string) error {
	if b == nil {
		return &MixerError{Kind: ErrZeroDimension, Field: field}
	}
	total, err := CheckedSampleCount(b.channels, b.frames)
	if err != nil {
		return err
	}
	if _, err := ValidateSampleRate(b.sampleRateHz); err != nil {
		return err
	}
	if len(b.samples) != total {
		return &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%d samples", total),
			Got:      fmt.Sprintf("%d samples", len(b.samples)),
		}
	}
	return nil
}

// Sanitize flushes all subnormals and -0.0 to +0.0 in-place, failing if any sample is non-finite.
func (b *AudioBlock) Sanitize() error {
	if err := b.validateInitialized("block"); err != nil {
		return err
	}
	for _, s := range b.samples {
		if !isFinite64(s) {
			return &MixerError{Kind: ErrNonFiniteOutput}
		}
	}
	for i, s := range b.samples {
		b.samples[i] = flushDenormalUnchecked(s)
	}
	return nil
}

// Channel returns the contiguous slice for channel ch.
func (b *AudioBlock) Channel(ch int) ([]float64, error) {
	if err := b.validateInitialized("block"); err != nil {
		return nil, err
	}
	if ch < 0 || ch >= b.channels {
		return nil, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "channel",
			Detail: fmt.Sprintf("channel %d outside [0, %d)", ch, b.channels),
		}
	}
	start := ch * b.frames
	return b.samples[start : start+b.frames], nil
}

// ChannelMut returns a mutable contiguous slice for channel ch.
func (b *AudioBlock) ChannelMut(ch int) ([]float64, error) {
	return b.Channel(ch)
}

const f64Epsilon = 2.2204460492503131e-16

// CheckCompatible verifies matching (channels, frames, sampleRateHz) with other.
func (b *AudioBlock) CheckCompatible(other *AudioBlock) error {
	if b == nil || other == nil {
		return &MixerError{Kind: ErrDimensionMismatch, Expected: "non-nil block", Got: "nil"}
	}
	if err := b.validateInitialized("block"); err != nil {
		return err
	}
	if err := other.validateInitialized("other"); err != nil {
		return err
	}
	if b.channels != other.channels || b.frames != other.frames {
		return &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%dch x %dfr", b.channels, b.frames),
			Got:      fmt.Sprintf("%dch x %dfr", other.channels, other.frames),
		}
	}
	if math.Abs(b.sampleRateHz-other.sampleRateHz) > f64Epsilon {
		return &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%g Hz", b.sampleRateHz),
			Got:      fmt.Sprintf("%g Hz", other.sampleRateHz),
		}
	}
	return nil
}

// CopyFrom atomically copies src into b after validating geometry and finiteness.
func (b *AudioBlock) CopyFrom(src *AudioBlock) error {
	if err := b.CheckCompatible(src); err != nil {
		return err
	}
	for _, s := range src.samples {
		if _, err := ValidateFinite("sample", s); err != nil {
			return err
		}
	}
	for i, s := range src.samples {
		b.samples[i] = flushDenormalUnchecked(s)
	}
	return nil
}

// AccumulateFrom atomically accumulates src * gain into b.
func (b *AudioBlock) AccumulateFrom(src *AudioBlock, gain float64) error {
	if err := b.CheckCompatible(src); err != nil {
		return err
	}
	g, err := ValidateFinite("gain", gain)
	if err != nil {
		return err
	}
	for i := range b.samples {
		dstS := b.samples[i]
		srcS := src.samples[i]
		if !isFinite64(dstS) || !isFinite64(srcS) {
			return &MixerError{Kind: ErrNonFiniteInput, Field: "sample"}
		}
		sum := dstS + srcS*g
		if !isFinite64(sum) {
			return &MixerError{Kind: ErrNonFiniteOutput}
		}
	}
	for i := range b.samples {
		b.samples[i] = flushDenormalUnchecked(b.samples[i] + src.samples[i]*g)
	}
	return nil
}

// ToInterleavedF64 exports samples atomically to interleaved float64.
func (b *AudioBlock) ToInterleavedF64(out []float64) error {
	if err := b.validateInitialized("block"); err != nil {
		return err
	}
	if len(out) != len(b.samples) {
		return &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%d samples", len(b.samples)),
			Got:      fmt.Sprintf("%d samples", len(out)),
		}
	}
	for _, s := range b.samples {
		if !isFinite64(s) {
			return &MixerError{Kind: ErrNonFiniteOutput}
		}
	}
	for f := 0; f < b.frames; f++ {
		base := f * b.channels
		for ch := 0; ch < b.channels; ch++ {
			out[base+ch] = flushDenormalUnchecked(b.samples[ch*b.frames+f])
		}
	}
	return nil
}

// ToInterleavedF32 exports samples atomically to interleaved float32 clamped to [-1.0, 1.0].
func (b *AudioBlock) ToInterleavedF32(out []float32) error {
	if err := b.validateInitialized("block"); err != nil {
		return err
	}
	if len(out) != len(b.samples) {
		return &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%d samples", len(b.samples)),
			Got:      fmt.Sprintf("%d samples", len(out)),
		}
	}
	for _, s := range b.samples {
		if _, err := F64ToF32Audio(s); err != nil {
			return err
		}
	}
	for f := 0; f < b.frames; f++ {
		base := f * b.channels
		for ch := 0; ch < b.channels; ch++ {
			val, err := F64ToF32Audio(b.samples[ch*b.frames+f])
			if err != nil {
				return err
			}
			out[base+ch] = val
		}
	}
	return nil
}

// ToInterleavedF32Finite exports samples atomically to interleaved float32 clamped to finite bounds.
func (b *AudioBlock) ToInterleavedF32Finite(out []float32) error {
	if err := b.validateInitialized("block"); err != nil {
		return err
	}
	if len(out) != len(b.samples) {
		return &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%d samples", len(b.samples)),
			Got:      fmt.Sprintf("%d samples", len(out)),
		}
	}
	for _, s := range b.samples {
		if _, err := F64ToF32Finite(s); err != nil {
			return err
		}
	}
	for f := 0; f < b.frames; f++ {
		base := f * b.channels
		for ch := 0; ch < b.channels; ch++ {
			val, err := F64ToF32Finite(b.samples[ch*b.frames+f])
			if err != nil {
				return err
			}
			out[base+ch] = val
		}
	}
	return nil
}

// ToInterleavedI16 exports samples atomically to interleaved int16 PCM clamped to [-1.0, 1.0].
func (b *AudioBlock) ToInterleavedI16(out []int16) error {
	if err := b.validateInitialized("block"); err != nil {
		return err
	}
	if len(out) != len(b.samples) {
		return &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%d samples", len(b.samples)),
			Got:      fmt.Sprintf("%d samples", len(out)),
		}
	}
	for _, s := range b.samples {
		if _, err := F64ToI16PCM(s); err != nil {
			return err
		}
	}
	for f := 0; f < b.frames; f++ {
		base := f * b.channels
		for ch := 0; ch < b.channels; ch++ {
			val, err := F64ToI16PCM(b.samples[ch*b.frames+f])
			if err != nil {
				return err
			}
			out[base+ch] = val
		}
	}
	return nil
}
