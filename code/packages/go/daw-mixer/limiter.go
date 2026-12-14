package dawmixer

import (
	"fmt"
	"math"
)

var truePeakPhases = [3][4]float64{
	{-0.0703125, 0.8671875, 0.2265625, -0.0234375},
	{-0.0625, 0.5625, 0.5625, -0.0625},
	{-0.0234375, 0.2265625, 0.8671875, -0.0703125},
}

// MeterSnapshot holds aggregate level measurements for an AudioBlock.
type MeterSnapshot struct {
	SamplePeak     float64
	RMS            float64
	TruePeak       float64
	SamplePeakDBFS float64
	TruePeakDBFS   float64
}

// LimiterTelemetry holds diagnostics emitted by SafetyLimiter.ProcessBlock.
type LimiterTelemetry struct {
	InputTruePeak  float64
	OutputPeak     float64
	MinGainApplied float64
	ClampedSamples int
}

// MeterDetector computes sample peak, overflow-safe RMS, and 4x polyphase true-peak.
type MeterDetector struct{}

// MeasureBlock computes SamplePeak, RMS, TruePeak, and dBFS readings for block.
func (MeterDetector) MeasureBlock(block *AudioBlock) (MeterSnapshot, error) {
	return MeasureBlock(block)
}

// MeasureBlock computes SamplePeak, RMS, TruePeak, and dBFS readings for block.
func MeasureBlock(block *AudioBlock) (MeterSnapshot, error) {
	if err := block.validateInitialized("block"); err != nil {
		return MeterSnapshot{}, err
	}
	samples := block.Samples()
	for _, s := range samples {
		if _, err := ValidateFinite("sample", s); err != nil {
			return MeterSnapshot{}, err
		}
	}

	samplePeak := 0.0
	for _, s := range samples {
		a := math.Abs(s)
		if a > samplePeak {
			samplePeak = a
		}
	}
	samplePeak = flushDenormalUnchecked(samplePeak)

	rms := 0.0
	if samplePeak > 0.0 {
		sumSq := 0.0
		for _, s := range samples {
			norm := s / samplePeak
			sumSq += norm * norm
		}
		meanSq := sumSq / float64(len(samples))
		val := samplePeak * math.Sqrt(meanSq)
		if !isFinite64(val) {
			return MeterSnapshot{}, &MixerError{Kind: ErrNonFiniteOutput}
		}
		rms = flushDenormalUnchecked(val)
	}

	truePeak := samplePeak
	for ch := 0; ch < block.Channels(); ch++ {
		chSlice, err := block.Channel(ch)
		if err != nil {
			return MeterSnapshot{}, err
		}
		chTP, err := measureChannelTruePeak(chSlice, samplePeak)
		if err != nil {
			return MeterSnapshot{}, err
		}
		if chTP > truePeak {
			truePeak = chTP
		}
	}
	truePeak = flushDenormalUnchecked(truePeak)

	spDB, err := amplitudeToDBFSFloored(samplePeak)
	if err != nil {
		return MeterSnapshot{}, err
	}
	tpDB, err := amplitudeToDBFSFloored(truePeak)
	if err != nil {
		return MeterSnapshot{}, err
	}

	return MeterSnapshot{
		SamplePeak:     samplePeak,
		RMS:            rms,
		TruePeak:       truePeak,
		SamplePeakDBFS: spDB,
		TruePeakDBFS:   tpDB,
	}, nil
}

func amplitudeToDBFSFloored(amp float64) (float64, error) {
	if !isFinite64(amp) {
		return 0, &MixerError{Kind: ErrNonFiniteOutput}
	}
	if amp <= 0.0 {
		return MinGainDB, nil
	}
	db := 20.0 * math.Log10(amp)
	if !isFinite64(db) {
		return 0, &MixerError{Kind: ErrNonFiniteOutput}
	}
	if db < MinGainDB {
		db = MinGainDB
	}
	return flushDenormalUnchecked(db), nil
}

func measureChannelTruePeak(slice []float64, scaleHint float64) (float64, error) {
	peak := 0.0
	n := len(slice)
	for _, s := range slice {
		a := math.Abs(s)
		if a > peak {
			peak = a
		}
	}
	if n < 2 || peak == 0.0 {
		return peak, nil
	}

	scale := 1.0
	if scaleHint > 1.0e150 {
		scale = scaleHint
	}

	for i := 0; i < n; i++ {
		s0 := 0.0
		if i > 0 {
			s0 = slice[i-1] / scale
		}
		s1 := slice[i] / scale
		s2 := 0.0
		if i+1 < n {
			s2 = slice[i+1] / scale
		}
		s3 := 0.0
		if i+2 < n {
			s3 = slice[i+2] / scale
		}

		for _, coeffs := range truePeakPhases {
			interp := (coeffs[0]*s0 + coeffs[1]*s1 + coeffs[2]*s2 + coeffs[3]*s3) * scale
			if !isFinite64(interp) {
				return 0, &MixerError{Kind: ErrNonFiniteOutput}
			}
			a := math.Abs(interp)
			if a > peak {
				peak = a
			}
		}
	}
	return peak, nil
}

// SafetyLimiterConfig configures a SafetyLimiter.
type SafetyLimiterConfig struct {
	CeilingLinear    float64
	LookaheadSeconds float64
	ReleaseSeconds   float64
}

// DefaultSafetyLimiterConfig returns a 0 dBFS ceiling, 2 ms lookahead, 50 ms release config.
func DefaultSafetyLimiterConfig() SafetyLimiterConfig {
	return SafetyLimiterConfig{
		CeilingLinear:    1.0,
		LookaheadSeconds: 0.002,
		ReleaseSeconds:   0.05,
	}
}

type gainWindowEntry struct {
	idx  uint64
	gain float64
}

type gainDeque struct {
	buf  []gainWindowEntry
	head int
	len  int
}

func newGainDeque(capacity int) gainDeque {
	if capacity < 2 {
		capacity = 2
	}
	return gainDeque{buf: make([]gainWindowEntry, capacity)}
}

func (q *gainDeque) clear() {
	q.head = 0
	q.len = 0
}

func (q *gainDeque) clone() gainDeque {
	cp := make([]gainWindowEntry, len(q.buf))
	copy(cp, q.buf)
	return gainDeque{
		buf:  cp,
		head: q.head,
		len:  q.len,
	}
}

func (q *gainDeque) front() (gainWindowEntry, bool) {
	if q.len == 0 {
		return gainWindowEntry{}, false
	}
	return q.buf[q.head], true
}

func (q *gainDeque) back() (gainWindowEntry, bool) {
	if q.len == 0 {
		return gainWindowEntry{}, false
	}
	idx := (q.head + q.len - 1) % len(q.buf)
	return q.buf[idx], true
}

func (q *gainDeque) popFront() {
	if q.len == 0 {
		return
	}
	q.head = (q.head + 1) % len(q.buf)
	q.len--
}

func (q *gainDeque) popBack() {
	if q.len == 0 {
		return
	}
	q.len--
}

func (q *gainDeque) pushBack(e gainWindowEntry) {
	if q.len == len(q.buf) {
		// Defensive resize preserving FIFO order if capacity is reached.
		newCap := len(q.buf) * 2
		if newCap < 4 {
			newCap = 4
		}
		nb := make([]gainWindowEntry, newCap)
		for i := 0; i < q.len; i++ {
			nb[i] = q.buf[(q.head+i)%len(q.buf)]
		}
		q.buf = nb
		q.head = 0
	}
	idx := (q.head + q.len) % len(q.buf)
	q.buf[idx] = e
	q.len++
}

// SafetyLimiter is a brickwall true-peak safety limiter with optional lookahead.
// Also exported via the TruePeakLimiter alias for DAW02 naming parity.
type SafetyLimiter struct {
	initialized     bool
	channels        int
	sampleRateHz    float64
	ceilingLinear   float64
	lookaheadFrames int
	releaseCoeff    float64
	attackCoeff     float64
	delayLines      [][]float64
	delayPos        int
	tpHist          [][3]float64
	outTPHist       [][3]float64
	gainWindow      gainDeque
	sampleCounter   uint64
	gainEnvelope    float64
}

// TruePeakLimiter is an alias for SafetyLimiter.
type TruePeakLimiter = SafetyLimiter

// NewSafetyLimiter constructs a validated SafetyLimiter.
func NewSafetyLimiter(channels int, sampleRateHz float64, cfg SafetyLimiterConfig) (*SafetyLimiter, error) {
	ch, err := ValidateChannels(channels)
	if err != nil {
		return nil, err
	}
	sr, err := ValidateSampleRate(sampleRateHz)
	if err != nil {
		return nil, err
	}

	ceiling, err := ValidateFinite("ceiling_linear", cfg.CeilingLinear)
	if err != nil {
		return nil, err
	}
	if ceiling <= 0.0 || ceiling > 1.0 {
		return nil, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "ceiling_linear",
			Detail: fmt.Sprintf("%g not in (0.0, 1.0]", ceiling),
		}
	}

	if !isFinite64(cfg.LookaheadSeconds) {
		return nil, &MixerError{Kind: ErrNonFiniteInput, Field: "lookahead_seconds"}
	}
	// Check lower bound before FTZ flushing so negative subnormals fail closed (CWE-20).
	if cfg.LookaheadSeconds < 0.0 || cfg.LookaheadSeconds > MaxLookaheadSeconds {
		return nil, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "lookahead_seconds",
			Detail: fmt.Sprintf("%g not in [0.0, %g]", cfg.LookaheadSeconds, MaxLookaheadSeconds),
		}
	}
	lookahead := flushDenormalUnchecked(cfg.LookaheadSeconds)

	release, err := ValidateFinite("release_seconds", cfg.ReleaseSeconds)
	if err != nil {
		return nil, err
	}
	if release < MinReleaseSeconds || release > MaxReleaseSeconds {
		return nil, &MixerError{
			Kind:   ErrOutOfRange,
			Field:  "release_seconds",
			Detail: fmt.Sprintf("%g not in [%g, %g]", release, MinReleaseSeconds, MaxReleaseSeconds),
		}
	}

	lookaheadFrames := int(math.Round(lookahead * sr))
	var delayLines [][]float64
	if lookaheadFrames > 0 {
		delayLines = make([][]float64, ch)
		for i := 0; i < ch; i++ {
			delayLines[i] = make([]float64, lookaheadFrames)
		}
	}

	releaseCoeff := math.Exp(-1.0 / (release * sr))
	attackCoeff := 0.0
	if lookaheadFrames > 0 {
		attackCoeff = math.Exp(-3.0 / float64(lookaheadFrames))
	}

	return &SafetyLimiter{
		initialized:     true,
		channels:        ch,
		sampleRateHz:    sr,
		ceilingLinear:   ceiling,
		lookaheadFrames: lookaheadFrames,
		releaseCoeff:    releaseCoeff,
		attackCoeff:     attackCoeff,
		delayLines:      delayLines,
		tpHist:          make([][3]float64, ch),
		outTPHist:       make([][3]float64, ch),
		gainWindow:      newGainDeque(lookaheadFrames + 2),
		gainEnvelope:    1.0,
	}, nil
}

// Clone returns a deep copy of the SafetyLimiter.
func (l *SafetyLimiter) Clone() *SafetyLimiter {
	if l == nil {
		return nil
	}
	delayCopy := make([][]float64, len(l.delayLines))
	for i, line := range l.delayLines {
		cp := make([]float64, len(line))
		copy(cp, line)
		delayCopy[i] = cp
	}
	tpCopy := make([][3]float64, len(l.tpHist))
	copy(tpCopy, l.tpHist)
	outCopy := make([][3]float64, len(l.outTPHist))
	copy(outCopy, l.outTPHist)

	return &SafetyLimiter{
		initialized:     l.initialized,
		channels:        l.channels,
		sampleRateHz:    l.sampleRateHz,
		ceilingLinear:   l.ceilingLinear,
		lookaheadFrames: l.lookaheadFrames,
		releaseCoeff:    l.releaseCoeff,
		attackCoeff:     l.attackCoeff,
		delayLines:      delayCopy,
		delayPos:        l.delayPos,
		tpHist:          tpCopy,
		outTPHist:       outCopy,
		gainWindow:      l.gainWindow.clone(),
		sampleCounter:   l.sampleCounter,
		gainEnvelope:    l.gainEnvelope,
	}
}

// Channels returns the configured channel count.
func (l *SafetyLimiter) Channels() int {
	if l == nil {
		return 0
	}
	return l.channels
}

// SampleRateHz returns the configured sample rate in Hz.
func (l *SafetyLimiter) SampleRateHz() float64 {
	if l == nil {
		return 0.0
	}
	return l.sampleRateHz
}

// CeilingLinear returns the brickwall ceiling in (0.0, 1.0].
func (l *SafetyLimiter) CeilingLinear() float64 {
	if l == nil {
		return 0.0
	}
	return l.ceilingLinear
}

// LookaheadFrames returns the lookahead delay in frames.
func (l *SafetyLimiter) LookaheadFrames() int {
	if l == nil {
		return 0
	}
	return l.lookaheadFrames
}

// Reset clears delay lines and gain envelope without reallocating.
func (l *SafetyLimiter) Reset() {
	if l == nil || !l.initialized {
		return
	}
	for _, line := range l.delayLines {
		for i := range line {
			line[i] = 0.0
		}
	}
	l.delayPos = 0
	for i := range l.tpHist {
		l.tpHist[i] = [3]float64{}
	}
	for i := range l.outTPHist {
		l.outTPHist[i] = [3]float64{}
	}
	l.gainWindow.clear()
	l.sampleCounter = 0
	l.gainEnvelope = 1.0
}

func (l *SafetyLimiter) validateInitialized() error {
	if l == nil || !l.initialized || l.channels <= 0 || l.sampleRateHz <= 0 ||
		len(l.tpHist) != l.channels || len(l.outTPHist) != l.channels {
		return &MixerError{Kind: ErrZeroDimension, Field: "limiter"}
	}
	return nil
}

// ProcessBlock processes block in-place through the brickwall limiter.
// Atomic on validation errors.
func (l *SafetyLimiter) ProcessBlock(block *AudioBlock) (LimiterTelemetry, error) {
	if err := l.validateInitialized(); err != nil {
		return LimiterTelemetry{}, err
	}
	if err := block.validateInitialized("block"); err != nil {
		return LimiterTelemetry{}, err
	}
	if block.Channels() != l.channels {
		return LimiterTelemetry{}, &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%d channels", l.channels),
			Got:      fmt.Sprintf("%d channels", block.Channels()),
		}
	}
	if math.Abs(block.SampleRateHz()-l.sampleRateHz) > f64Epsilon {
		return LimiterTelemetry{}, &MixerError{
			Kind:     ErrDimensionMismatch,
			Expected: fmt.Sprintf("%g Hz", l.sampleRateHz),
			Got:      fmt.Sprintf("%g Hz", block.SampleRateHz()),
		}
	}
	for _, s := range block.Samples() {
		if _, err := ValidateFinite("sample", s); err != nil {
			return LimiterTelemetry{}, err
		}
	}

	frames := block.Frames()
	channels := l.channels
	inputTruePeak := 0.0
	outputPeak := 0.0
	minGainApplied := 1.0
	clampedSamples := 0
	var outSamples [MaxChannels]float64

	for f := 0; f < frames; f++ {
		frameTP := 0.0
		for ch := 0; ch < channels; ch++ {
			chSlice, err := block.Channel(ch)
			if err != nil {
				return LimiterTelemetry{}, err
			}
			s := flushDenormalUnchecked(chSlice[f])
			absS := math.Abs(s)
			if absS > frameTP {
				frameTP = absS
			}
			hist := l.tpHist[ch]
			h0, h1, h2 := hist[0], hist[1], hist[2]
			frameTP = math.Max(frameTP, evalPolyphaseWindow([4]float64{h0, h1, h2, s}))
			frameTP = math.Max(frameTP, evalPolyphaseWindow([4]float64{h1, h2, s, 0.0}))
			if f == 1 {
				frameTP = math.Max(frameTP, evalPolyphaseWindow([4]float64{0.0, h2, s, 0.0}))
			} else if f == 2 {
				frameTP = math.Max(frameTP, evalPolyphaseWindow([4]float64{0.0, h1, h2, s}))
			}
			l.tpHist[ch] = [3]float64{h1, h2, s}
		}

		if frameTP > inputTruePeak {
			inputTruePeak = frameTP
		}

		reqGain := 1.0
		if frameTP > l.ceilingLinear {
			reqGain = clamp64(l.ceilingLinear/frameTP, 0.0, 1.0)
		}

		targetGain := reqGain
		if l.lookaheadFrames > 0 {
			idx := l.sampleCounter
			for {
				back, ok := l.gainWindow.back()
				if !ok || back.gain < reqGain {
					break
				}
				l.gainWindow.popBack()
			}
			l.gainWindow.pushBack(gainWindowEntry{idx: idx, gain: reqGain})
			var windowStart uint64
			if idx > uint64(l.lookaheadFrames) {
				windowStart = idx - uint64(l.lookaheadFrames)
			}
			for {
				front, ok := l.gainWindow.front()
				if !ok || front.idx >= windowStart {
					break
				}
				l.gainWindow.popFront()
			}
			if front, ok := l.gainWindow.front(); ok {
				targetGain = front.gain
			} else {
				targetGain = 1.0
			}
		}

		if targetGain < l.gainEnvelope {
			if l.lookaheadFrames == 0 {
				l.gainEnvelope = targetGain
			} else {
				l.gainEnvelope = targetGain + l.attackCoeff*(l.gainEnvelope-targetGain)
			}
		} else {
			l.gainEnvelope = 1.0 - l.releaseCoeff*(1.0-l.gainEnvelope)
		}
		l.gainEnvelope = clamp64(l.gainEnvelope, 0.0, 1.0)

		for ch := 0; ch < channels; ch++ {
			chSlice, err := block.ChannelMut(ch)
			if err != nil {
				return LimiterTelemetry{}, err
			}
			inS := flushDenormalUnchecked(chSlice[f])
			if l.lookaheadFrames > 0 {
				line := l.delayLines[ch]
				delayed := line[l.delayPos]
				line[l.delayPos] = inS
				outSamples[ch] = delayed
			} else {
				outSamples[ch] = inS
			}
		}

		gFrame := l.gainEnvelope
		ceiling := l.ceilingLinear
		for ch := 0; ch < channels; ch++ {
			u := outSamples[ch]
			absU := math.Abs(u)
			if absU > 0.0 {
				gFrame = math.Min(gFrame, clamp64(ceiling/absU, 0.0, 1.0))
				hist := l.outTPHist[ch]
				h0, h1, h2 := hist[0], hist[1], hist[2]
				for _, coeffs := range truePeakPhases {
					gFrame = math.Min(gFrame, constrainTruePeakGain(
						coeffs[0]*h0+coeffs[1]*h1+coeffs[2]*h2,
						coeffs[3]*u,
						ceiling,
					))
					gFrame = math.Min(gFrame, constrainTruePeakGain(
						coeffs[0]*h1+coeffs[1]*h2,
						coeffs[2]*u,
						ceiling,
					))
					gFrame = math.Min(gFrame, constrainTruePeakGain(
						coeffs[0]*h2,
						coeffs[1]*u,
						ceiling,
					))
					if f == 1 {
						gFrame = math.Min(gFrame, constrainTruePeakGain(
							coeffs[1]*h2,
							coeffs[2]*u,
							ceiling,
						))
					} else if f == 2 {
						gFrame = math.Min(gFrame, constrainTruePeakGain(
							coeffs[1]*h1+coeffs[2]*h2,
							coeffs[3]*u,
							ceiling,
						))
					}
				}
			}
		}
		gFrame = clamp64(gFrame, 0.0, 1.0)
		if gFrame < minGainApplied {
			minGainApplied = gFrame
		}
		wasClamped := gFrame < l.gainEnvelope

		for ch := 0; ch < channels; ch++ {
			if wasClamped {
				clampedSamples++
			}
			scaled := clamp64(outSamples[ch]*gFrame, -ceiling, ceiling)
			clean := flushDenormalUnchecked(scaled)
			chSlice, err := block.ChannelMut(ch)
			if err != nil {
				return LimiterTelemetry{}, err
			}
			chSlice[f] = clean
			hist := l.outTPHist[ch]
			l.outTPHist[ch] = [3]float64{hist[1], hist[2], clean}
			a := math.Abs(clean)
			if a > outputPeak {
				outputPeak = a
			}
		}

		if l.lookaheadFrames > 0 {
			l.delayPos = (l.delayPos + 1) % l.lookaheadFrames
		}
		if l.sampleCounter < math.MaxUint64 {
			l.sampleCounter++
		}
	}

	return LimiterTelemetry{
		InputTruePeak:  flushDenormalUnchecked(inputTruePeak),
		OutputPeak:     flushDenormalUnchecked(outputPeak),
		MinGainApplied: flushDenormalUnchecked(minGainApplied),
		ClampedSamples: clampedSamples,
	}, nil
}

func evalPolyphaseWindow(w [4]float64) float64 {
	scale := math.Max(math.Max(math.Abs(w[0]), math.Abs(w[1])), math.Max(math.Abs(w[2]), math.Abs(w[3])))
	if scale == 0.0 {
		return 0.0
	}
	denom := 1.0
	if scale > 1.0e150 {
		denom = scale
	}
	x0, x1, x2, x3 := w[0]/denom, w[1]/denom, w[2]/denom, w[3]/denom
	peak := 0.0
	for _, coeffs := range truePeakPhases {
		interp := (coeffs[0]*x0 + coeffs[1]*x1 + coeffs[2]*x2 + coeffs[3]*x3) * denom
		if isFinite64(interp) {
			ia := math.Abs(interp)
			if ia > peak {
				peak = ia
			}
		}
	}
	return peak
}

func constrainTruePeakGain(a, b, ceiling float64) float64 {
	if b == 0.0 {
		return 1.0
	}
	if math.Abs(a) > ceiling {
		return 0.0
	}
	var raw float64
	if b > 0.0 {
		raw = (ceiling - a) / b
	} else {
		raw = (-ceiling - a) / b
	}
	if isFinite64(raw) {
		return clamp64(raw, 0.0, 1.0)
	}
	return 1.0
}
