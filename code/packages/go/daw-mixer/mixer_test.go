package dawmixer

import (
	"errors"
	"fmt"
	"math"
	"strings"
	"testing"
)

// Deterministic SplitMix64 PRNG for property-based tests (zero math/rand dependency).
type splitMix64 struct {
	state uint64
}

func newSplitMix64(seed uint64) *splitMix64 {
	return &splitMix64{state: seed}
}

func (s *splitMix64) nextU64() uint64 {
	s.state += 0x9e3779b97f4a7c15
	z := s.state
	z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9
	z = (z ^ (z >> 27)) * 0x94d049bb133111eb
	return z ^ (z >> 31)
}

func (s *splitMix64) bounded(n uint64) uint64 {
	if n == 0 {
		return 0
	}
	threshold := (^n + 1) % n
	for {
		x := s.nextU64()
		if x >= threshold {
			return x % n
		}
	}
}

func (s *splitMix64) unit() float64 {
	return float64(s.nextU64()>>11) / float64(uint64(1)<<53)
}

func (s *splitMix64) bipolar() float64 {
	return s.unit()*2.0 - 1.0
}

func assertHygienic(t *testing.T, v, lo, hi float64) {
	t.Helper()
	if !isFinite64(v) {
		t.Fatalf("non-finite sample %g", v)
	}
	if v < lo || v > hi {
		t.Fatalf("sample %g outside [%g, %g]", v, lo, hi)
	}
	if v != 0.0 && math.Abs(v) < SubnormalThreshold {
		t.Fatalf("subnormal sample %e", v)
	}
	if math.Float64bits(v) == math.Float64bits(math.Copysign(0, -1)) {
		t.Fatal("negative zero emitted")
	}
}

func TestBlockRoundtripAndPanEnergyConservation(t *testing.T) {
	blk, err := AudioBlockFromChannels(48000.0, [][]float64{{0.5, -0.5}, {0.25, -0.25}})
	if err != nil {
		t.Fatalf("AudioBlockFromChannels failed: %v", err)
	}
	interleaved := make([]float32, 4)
	if err := blk.ToInterleavedF32(interleaved); err != nil {
		t.Fatalf("ToInterleavedF32 failed: %v", err)
	}
	wantF32 := []float32{0.5, 0.25, -0.5, -0.25}
	for i := range wantF32 {
		if interleaved[i] != wantF32[i] {
			t.Fatalf("interleaved[%d] = %g, want %g", i, interleaved[i], wantF32[i])
		}
	}
	recovered, err := AudioBlockFromInterleavedF32(2, 2, 48000.0, interleaved)
	if err != nil {
		t.Fatalf("AudioBlockFromInterleavedF32 failed: %v", err)
	}
	if !recovered.Equal(blk) {
		t.Fatal("recovered block does not equal original")
	}
	if recovered.SampleCount() != 4 {
		t.Fatalf("SampleCount = %d, want 4", recovered.SampleCount())
	}

	// Sanitize + ToInterleavedF32Finite + Clone + Equal edge cases
	cloned := blk.Clone()
	if !cloned.Equal(blk) {
		t.Fatal("clone mismatch")
	}
	if err := cloned.Sanitize(); err != nil {
		t.Fatalf("Sanitize failed: %v", err)
	}
	fin32 := make([]float32, 4)
	if err := blk.ToInterleavedF32Finite(fin32); err != nil {
		t.Fatalf("ToInterleavedF32Finite failed: %v", err)
	}
	if (*AudioBlock)(nil).Clone() != nil {
		t.Fatal("nil Clone should be nil")
	}
	if !(*AudioBlock)(nil).Equal(nil) || (*AudioBlock)(nil).Equal(blk) {
		t.Fatal("nil Equal check failed")
	}

	for _, p := range []float64{-1.0, -0.5, 0.0, 0.35, 1.0} {
		l, r, err := ConstantPowerGains(p)
		if err != nil {
			t.Fatalf("ConstantPowerGains(%g) failed: %v", p, err)
		}
		energy := l*l + r*r
		if math.Abs(energy-1.0) >= 1e-12 {
			t.Fatalf("pan %g energy = %g", p, energy)
		}
	}

	// Multichannel pan distribution (1ch, 2ch, 3ch odd last channel)
	if g := ChannelPanGain(0.8, 0.6, 0, 1); g != 1.0 {
		t.Fatalf("mono pan gain = %g", g)
	}
	if g := ChannelPanGain(0.8, 0.6, 2, 3); math.Abs(g-math.Sqrt2/2.0) > 1e-12 {
		t.Fatalf("odd trailing channel pan gain = %g", g)
	}
	if g := ChannelPanGain(0.8, 0.6, 0, 3); g != 0.8 {
		t.Fatalf("even paired channel pan gain = %g", g)
	}
	if g := ChannelPanGain(0.8, 0.6, 1, 3); g != 0.6 {
		t.Fatalf("odd paired channel pan gain = %g", g)
	}
}

func TestStripSoloExclusiveAndMultiWithPrePostSends(t *testing.T) {
	mixer, err := NewMixerEngine(2, 4, 48000.0, 3)
	if err != nil {
		t.Fatalf("NewMixerEngine failed: %v", err)
	}
	s0, err := NewChannelStrip(2)
	if err != nil {
		t.Fatalf("NewChannelStrip failed: %v", err)
	}
	if err := s0.SetGainLinear(0.5); err != nil {
		t.Fatal(err)
	}
	if err := s0.SetPan(-1.0); err != nil {
		t.Fatal(err)
	}
	send0, err := NewAuxSend(1, 0.25, true)
	if err != nil {
		t.Fatal(err)
	}
	if err := s0.AddSend(send0); err != nil {
		t.Fatal(err)
	}

	s1, err := NewChannelStrip(2)
	if err != nil {
		t.Fatal(err)
	}
	if err := s1.SetGainLinear(1.0); err != nil {
		t.Fatal(err)
	}
	if err := s1.SetPan(1.0); err != nil {
		t.Fatal(err)
	}
	send1, err := NewAuxSend(1, 0.5, false)
	if err != nil {
		t.Fatal(err)
	}
	if err := s1.AddSend(send1); err != nil {
		t.Fatal(err)
	}
	if _, err := NewAuxSendDB(1, -6.0, false); err != nil {
		t.Fatal(err)
	}

	if _, err := mixer.AddStrip(s0); err != nil {
		t.Fatal(err)
	}
	if _, err := mixer.AddStrip(s1); err != nil {
		t.Fatal(err)
	}

	in0, err := AudioBlockFromChannels(48000.0, [][]float64{{1, 1, 1, 1}, {1, 1, 1, 1}})
	if err != nil {
		t.Fatal(err)
	}
	in1, err := AudioBlockFromChannels(48000.0, [][]float64{{0.8, 0.8, 0.8, 0.8}, {0.8, 0.8, 0.8, 0.8}})
	if err != nil {
		t.Fatal(err)
	}

	if err := mixer.SetStripSolo(0, true, SoloExclusive); err != nil {
		t.Fatal(err)
	}
	out, err := NewAudioBlock(2, 4, 48000.0)
	if err != nil {
		t.Fatal(err)
	}
	buses, err := mixer.ProcessWithBusOutputs([]*AudioBlock{in0.Clone(), in1.Clone()})
	if err != nil {
		t.Fatal(err)
	}
	if err := mixer.Process([]*AudioBlock{in0, in1}, out); err != nil {
		t.Fatal(err)
	}
	if !buses[0].Equal(out) {
		t.Fatal("master output mismatch")
	}

	b2c0, _ := buses[2].Channel(0)
	b2c1, _ := buses[2].Channel(1)
	if math.Abs(b2c0[0]-0.5) >= 1e-12 || b2c1[0] != 0.0 {
		t.Fatalf("bus2 unexpected L=%g R=%g", b2c0[0], b2c1[0])
	}
	b1c0, _ := buses[1].Channel(0)
	b1c1, _ := buses[1].Channel(1)
	if math.Abs(b1c0[0]-0.25) >= 1e-12 || math.Abs(b1c1[0]-0.25) >= 1e-12 {
		t.Fatalf("bus1 unexpected L=%g R=%g", b1c0[0], b1c1[0])
	}

	if err := mixer.SetStripSolo(1, true, SoloExclusive); err != nil {
		t.Fatal(err)
	}
	strips := mixer.Strips()
	if strips[0].IsSoloed() || !strips[1].IsSoloed() {
		t.Fatal("exclusive solo did not clear strip 0")
	}
	if err := mixer.SetStripSolo(0, true, SoloMulti); err != nil {
		t.Fatal(err)
	}
	strips = mixer.Strips()
	if !strips[0].IsSoloed() || !strips[1].IsSoloed() {
		t.Fatal("multi solo did not allow both strips")
	}
	if mixer.Channels() != 2 || mixer.Frames() != 4 || mixer.SampleRateHz() != 48000.0 {
		t.Fatal("mixer getters mismatch")
	}
	if s0.GainLinear() != 0.5 || s0.IsMuted() || s0.IsPolarityInverted() || s0.Pan() != -1.0 || s0.TargetBus() != 2 {
		t.Fatal("strip getters mismatch")
	}
}

func TestStripPolarityAndDBRoundtrip(t *testing.T) {
	lin, err := DBToLinear(-6.0)
	if err != nil {
		t.Fatal(err)
	}
	db, err := LinearToDB(lin)
	if err != nil {
		t.Fatal(err)
	}
	if math.Abs(db-(-6.0)) >= 1e-12 {
		t.Fatalf("dB round-trip got %g", db)
	}

	strip, err := NewChannelStrip(0)
	if err != nil {
		t.Fatal(err)
	}
	strip.SetPolarityInvert(true)
	if err := strip.SetPan(-1.0); err != nil {
		t.Fatal(err)
	}
	in, err := AudioBlockFromChannels(48000.0, [][]float64{{0.5, -0.25}})
	if err != nil {
		t.Fatal(err)
	}
	out, err := NewAudioBlock(1, 2, 48000.0)
	if err != nil {
		t.Fatal(err)
	}
	if err := strip.ProcessInto(in, false, out); err != nil {
		t.Fatal(err)
	}
	ch0, _ := out.Channel(0)
	if ch0[0] != -0.5 || ch0[1] != 0.25 {
		t.Fatalf("polarity invert got %v", ch0)
	}
	// Zero gain / muted fast path clears output
	strip.SetMute(true)
	if err := strip.ProcessInto(in, false, out); err != nil {
		t.Fatal(err)
	}
	ch0, _ = out.Channel(0)
	if ch0[0] != 0.0 || ch0[1] != 0.0 {
		t.Fatalf("muted output not cleared: %v", ch0)
	}
}

func TestAutomationCurvesAndRenderBlock(t *testing.T) {
	lane, err := NewAutomationLane(0.0)
	if err != nil {
		t.Fatal(err)
	}
	if lane.DefaultValue() != 0.0 || len(lane.Points()) != 0 {
		t.Fatal("empty lane state mismatch")
	}
	if v, err := lane.ValueAtTime(0.5); err != nil || v != 0.0 {
		t.Fatalf("empty lane ValueAtTime = %g, %v", v, err)
	}

	for _, pt := range []AutomationPoint{
		{TimeSeconds: 0.0, Value: 0.0, Curve: CurveLinear},
		{TimeSeconds: 0.5, Value: 1.0, Curve: CurveStep},
		{TimeSeconds: 1.0, Value: 2.0, Curve: CurveExponential},
		{TimeSeconds: 2.0, Value: 4.0, Curve: CurveLinear},
	} {
		if err := lane.AddPoint(pt); err != nil {
			t.Fatal(err)
		}
	}

	if v, err := lane.ValueAtTime(0.25); err != nil || math.Abs(v-0.5) >= 1e-12 {
		t.Fatalf("linear mid got %g, %v", v, err)
	}
	if v, err := lane.ValueAtTime(0.75); err != nil || math.Abs(v-1.0) >= 1e-12 {
		t.Fatalf("step mid got %g, %v", v, err)
	}
	if v, err := lane.ValueAtTime(1.5); err != nil || !(v > 2.0 && v < 3.0) {
		t.Fatalf("exp mid got %g, %v", v, err)
	}
	if v, err := lane.ValueAtTime(3.0); err != nil || v != 4.0 {
		t.Fatalf("after end got %g, %v", v, err)
	}

	// Before first point clamping
	shifted, err := AutomationLaneFromPoints(0.0, []AutomationPoint{{TimeSeconds: 1.0, Value: 5.0, Curve: CurveLinear}})
	if err != nil {
		t.Fatal(err)
	}
	if v, err := shifted.ValueAtTime(0.2); err != nil || v != 5.0 {
		t.Fatalf("before first got %g, %v", v, err)
	}

	block := make([]float64, 4)
	if err := lane.RenderBlock(0.0, 4.0, block); err != nil {
		t.Fatal(err)
	}
	want := []float64{0.0, 0.5, 1.0, 1.0}
	for i := range want {
		if math.Abs(block[i]-want[i]) >= 1e-12 {
			t.Fatalf("block[%d] = %g, want %g", i, block[i], want[i])
		}
	}
}

func TestMeterAndSafetyLimiterAndBusGraph(t *testing.T) {
	blk, err := AudioBlockFromChannels(48000.0, [][]float64{
		{0.0, 0.95, 0.95, 0.0},
		{0.0, 0.95, 0.95, 0.0},
	})
	if err != nil {
		t.Fatal(err)
	}
	var detector MeterDetector
	snap, err := detector.MeasureBlock(blk)
	if err != nil {
		t.Fatal(err)
	}
	if math.Abs(snap.SamplePeak-0.95) >= 1e-12 || snap.TruePeak <= 1.0 || snap.TruePeak < snap.SamplePeak {
		t.Fatalf("unexpected meter snap: %+v", snap)
	}

	ceiling, err := DBToLinear(-1.0)
	if err != nil {
		t.Fatal(err)
	}
	limiter, err := NewSafetyLimiter(2, 48000.0, SafetyLimiterConfig{
		CeilingLinear:    ceiling,
		LookaheadSeconds: 0.0,
		ReleaseSeconds:   0.05,
	})
	if err != nil {
		t.Fatal(err)
	}
	if limiter.Channels() != 2 || limiter.SampleRateHz() != 48000.0 || limiter.CeilingLinear() != ceiling || limiter.LookaheadFrames() != 0 {
		t.Fatal("limiter getters mismatch")
	}
	tel, err := limiter.ProcessBlock(blk)
	if err != nil {
		t.Fatal(err)
	}
	if tel.OutputPeak > ceiling+1e-12 {
		t.Fatalf("output peak %g > ceiling %g", tel.OutputPeak, ceiling)
	}
	for _, s := range blk.Samples() {
		if math.Abs(s) > ceiling+1e-12 {
			t.Fatalf("sample %g > ceiling %g", s, ceiling)
		}
	}
	post, err := MeasureBlock(blk)
	if err != nil {
		t.Fatal(err)
	}
	if post.TruePeak > ceiling+1e-9 {
		t.Fatalf("post true_peak %g > ceiling %g", post.TruePeak, ceiling)
	}
	limiter.Reset()

	// Diamond DAG + bus stage knobs + atomic cycle rejection
	mixer, err := NewStudioMixer(2, 4, 48000.0, 4)
	if err != nil {
		t.Fatal(err)
	}
	if err := mixer.SetBusParent(3, true, 1); err != nil {
		t.Fatal(err)
	}
	send, _ := NewAuxSend(2, 0.5, false)
	if err := mixer.AddBusSend(3, send); err != nil {
		t.Fatal(err)
	}
	if err := mixer.SetBusGainLinear(1, 0.8); err != nil {
		t.Fatal(err)
	}
	if err := mixer.SetBusGainDB(2, -3.0); err != nil {
		t.Fatal(err)
	}
	if err := mixer.SetBusPan(1, -0.5); err != nil {
		t.Fatal(err)
	}
	if err := mixer.SetBusPan(2, 0.5); err != nil {
		t.Fatal(err)
	}
	if err := mixer.SetBusMute(1, false); err != nil {
		t.Fatal(err)
	}
	if err := mixer.SetBusPolarityInvert(2, true); err != nil {
		t.Fatal(err)
	}
	cfg := DefaultSafetyLimiterConfig()
	if err := mixer.SetBusLimiter(0, &cfg); err != nil {
		t.Fatal(err)
	}
	if len(mixer.TopoOrder()) != 4 {
		t.Fatal("topo order len != 4")
	}

	prevBuses := mixer.Buses()
	prevOrder := mixer.TopoOrder()
	if err := mixer.SetBusParent(0, true, 3); !errors.Is(err, ErrCycleDetected) {
		t.Fatalf("expected ErrCycleDetected, got %v", err)
	}
	if len(mixer.Buses()) != len(prevBuses) || len(mixer.TopoOrder()) != len(prevOrder) {
		t.Fatal("state mutated on cycle error")
	}
	for i := range prevOrder {
		if mixer.TopoOrder()[i] != prevOrder[i] {
			t.Fatal("topoOrder mutated on cycle error")
		}
	}

	// Pre-fader bus send & bus limiter removal
	preBusSend, _ := NewAuxSend(0, 0.25, true)
	if err := mixer.AddBusSend(3, preBusSend); err != nil {
		t.Fatal(err)
	}
	strip, _ := NewChannelStrip(3)
	if _, err := mixer.AddStrip(strip); err != nil {
		t.Fatal(err)
	}
	inBlk, _ := AudioBlockFromChannels(48000.0, [][]float64{{0.5, 0.5, 0.5, 0.5}, {0.5, 0.5, 0.5, 0.5}})
	masterOut, _ := NewAudioBlock(2, 4, 48000.0)
	if err := mixer.Process([]*AudioBlock{inBlk}, masterOut); err != nil {
		t.Fatalf("diamond DAG process failed: %v", err)
	}
	if err := mixer.SetBusLimiter(0, nil); err != nil {
		t.Fatal(err)
	}
	if p, ok := mixer.Buses()[0].ParentBus(); ok || p != 0 {
		t.Fatal("bus 0 should have no parent")
	}
	if p, ok := mixer.Buses()[3].ParentBus(); !ok || p != 1 {
		t.Fatal("bus 3 parent mismatch")
	}
	if len(mixer.Buses()[3].Sends()) != 2 {
		t.Fatal("bus 3 sends len mismatch")
	}
	if mixer.Buses()[0].Limiter() != nil {
		t.Fatal("bus 0 limiter should be nil after removal")
	}
}

func TestWarrantExamplesAndClaims(t *testing.T) {
	// Warrant examples from code/specs/daw-mixer.warrant
	if sr, err := ValidateSampleRate(48000); err != nil || sr != 48000 {
		t.Fatalf("rate_48000_ok: %g, %v", sr, err)
	}
	if _, err := ValidateSampleRate(0); !errors.Is(err, ErrZeroDivision) {
		t.Fatalf("rate_zero_rejected: %v", err)
	}
	if _, err := ValidateSampleRate(-1); !errors.Is(err, ErrOutOfRange) {
		t.Fatalf("rate_negative_rejected: %v", err)
	}
	if _, err := ValidateSampleRate(384001); !errors.Is(err, ErrOutOfRange) {
		t.Fatalf("rate_over_max_rejected: %v", err)
	}

	if ch, err := ValidateChannels(16); err != nil || ch != 16 {
		t.Fatalf("channels_16_ok: %d, %v", ch, err)
	}
	if _, err := ValidateChannels(0); !errors.Is(err, ErrZeroDimension) {
		t.Fatalf("channels_zero_rejected: %v", err)
	}
	if _, err := ValidateChannels(17); !errors.Is(err, ErrLimitExceeded) {
		t.Fatalf("channels_17_rejected: %v", err)
	}

	if fr, err := ValidateFrames(65536); err != nil || fr != 65536 {
		t.Fatalf("frames_65536_ok: %d, %v", fr, err)
	}
	if _, err := ValidateFrames(0); !errors.Is(err, ErrZeroDimension) {
		t.Fatalf("frames_zero_rejected: %v", err)
	}
	if _, err := ValidateFrames(65537); !errors.Is(err, ErrLimitExceeded) {
		t.Fatalf("frames_65537_rejected: %v", err)
	}

	if b, err := ValidateBusCount(32); err != nil || b != 32 {
		t.Fatalf("buses_32_ok: %d, %v", b, err)
	}
	if _, err := ValidateBusCount(0); !errors.Is(err, ErrOutOfRange) {
		t.Fatalf("buses_zero_rejected: %v", err)
	}
	if _, err := ValidateBusCount(33); !errors.Is(err, ErrLimitExceeded) {
		t.Fatalf("buses_33_rejected: %v", err)
	}

	if st, err := ValidateStripCount(128); err != nil || st != 128 {
		t.Fatalf("strips_128_ok: %d, %v", st, err)
	}
	if _, err := ValidateStripCount(129); !errors.Is(err, ErrLimitExceeded) {
		t.Fatalf("strips_129_rejected: %v", err)
	}

	if se, err := ValidateSendCount(256); err != nil || se != 256 {
		t.Fatalf("sends_256_ok: %d, %v", se, err)
	}
	if _, err := ValidateSendCount(257); !errors.Is(err, ErrLimitExceeded) {
		t.Fatalf("sends_257_rejected: %v", err)
	}

	if ap, err := ValidateAutomationPoints(65536); err != nil || ap != 65536 {
		t.Fatalf("auto_points_65536_ok: %d, %v", ap, err)
	}
	if _, err := ValidateAutomationPoints(65537); !errors.Is(err, ErrLimitExceeded) {
		t.Fatalf("auto_points_65537_rejected: %v", err)
	}

	if n, err := CheckedBlockSamples(2, 1024); err != nil || n != 2048 {
		t.Fatalf("block_samples_stereo_1024: %d, %v", n, err)
	}
	if n, err := CheckedBlockSamples(16, 65536); err != nil || n != 1048576 {
		t.Fatalf("block_samples_max: %d, %v", n, err)
	}

	if _, err := CheckBusEdge(2, 2); !errors.Is(err, ErrCycleDetected) {
		t.Fatalf("self_loop_rejected: %v", err)
	}
	if ok, err := CheckBusEdge(1, 0); err != nil || !ok {
		t.Fatalf("acyclic_bus_edge_ok: %v, %v", ok, err)
	}

	if got := ClampPanBps(15000); got != 10000 {
		t.Fatalf("pan_pos_clamped: %d", got)
	}
	if got := ClampPanBps(-15000); got != -10000 {
		t.Fatalf("pan_neg_clamped: %d", got)
	}
	if got := ClampI16Sample(50000); got != 32767 {
		t.Fatalf("i16_pos_clamped: %d", got)
	}
	if got := ClampI16Sample(-50000); got != -32768 {
		t.Fatalf("i16_neg_clamped: %d", got)
	}
	if got := FlushSubnormalAbs(5, 10); got != 0 {
		t.Fatalf("ftz_flushes_below_threshold: %d", got)
	}
	if got := FlushSubnormalAbs(10, 10); got != 10 {
		t.Fatalf("ftz_preserves_at_threshold: %d", got)
	}

	// Warrant claims
	for _, p := range []int{math.MinInt, -50000, -10000, -1, 0, 5000, 10000, 50000, math.MaxInt} {
		got := ClampPanBps(p)
		if got < -10000 || got > 10000 {
			t.Fatalf("pan_always_bounded violated for %d: %d", p, got)
		}
	}
	for _, s := range []int{math.MinInt, -40000, -32768, 0, 32767, 40000, math.MaxInt} {
		got := ClampI16Sample(s)
		if got < -32768 || got > 32767 {
			t.Fatalf("i16_always_bounded violated for %d: %d", s, got)
		}
	}
	for _, b := range []int{-5, 0, 1, 15, 31, 999} {
		if _, err := CheckBusEdge(b, b); !errors.Is(err, ErrCycleDetected) {
			t.Fatalf("self_loop_always_rejected violated for %d: %v", b, err)
		}
	}
	for _, thresh := range []uint64{0, 1, 100, math.MaxUint64} {
		if got := FlushSubnormalAbs(0, thresh); got != 0 {
			t.Fatalf("ftz_zero_stays_zero violated for %d: %d", thresh, got)
		}
	}
}

func TestHostileInputsAndErrorPaths(t *testing.T) {
	nonFinites := []float64{math.NaN(), math.Inf(1), math.Inf(-1)}
	for _, bad := range nonFinites {
		if _, err := FlushDenormal(bad); !errors.Is(err, ErrNonFiniteOutput) {
			t.Fatalf("FlushDenormal(%g) got %v", bad, err)
		}
		if _, err := NewAudioBlock(2, 16, bad); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatalf("NewAudioBlock(%g) got %v", bad, err)
		}
		if _, err := AudioBlockFromChannels(48000.0, [][]float64{{0.0, bad}}); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatalf("AudioBlockFromChannels(%g) got %v", bad, err)
		}
		if _, err := AudioBlockFromInterleavedF64(1, 2, 48000.0, []float64{0.1, bad}); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatalf("AudioBlockFromInterleavedF64(%g) got %v", bad, err)
		}
		if _, err := DBToLinear(bad); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatalf("DBToLinear(%g) got %v", bad, err)
		}
		if _, err := LinearToDB(bad); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatalf("LinearToDB(%g) got %v", bad, err)
		}
		if _, _, err := ConstantPowerGains(bad); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatalf("ConstantPowerGains(%g) got %v", bad, err)
		}
		if _, err := NewAutomationLane(bad); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatalf("NewAutomationLane(%g) got %v", bad, err)
		}
		cfg := DefaultSafetyLimiterConfig()
		cfg.CeilingLinear = bad
		if _, err := NewSafetyLimiter(2, 48000.0, cfg); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatalf("NewSafetyLimiter(%g) got %v", bad, err)
		}
		if _, err := F64ToF32Audio(bad); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatalf("F64ToF32Audio(%g) got %v", bad, err)
		}
		if _, err := F64ToF32Finite(bad); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatalf("F64ToF32Finite(%g) got %v", bad, err)
		}
		if _, err := F64ToI16PCM(bad); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatalf("F64ToI16PCM(%g) got %v", bad, err)
		}
	}

	for _, bad32 := range []float32{float32(math.NaN()), float32(math.Inf(1)), float32(math.Inf(-1))} {
		if _, err := AudioBlockFromInterleavedF32(1, 2, 48000.0, []float32{0, bad32}); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatalf("AudioBlockFromInterleavedF32(%g) got %v", bad32, err)
		}
	}

	// Subnormals and -0.0 flush to canonical +0.0
	subnormals := []float64{math.Copysign(0, -1), 1.0e-310, -1.0e-310, 1.0e-35, -1.0e-35}
	for _, s := range subnormals {
		flushed, err := FlushDenormal(s)
		if err != nil || math.Float64bits(flushed) != 0 {
			t.Fatalf("FlushDenormal(%e) = %e, %v", s, flushed, err)
		}
	}
	blk, err := AudioBlockFromChannels(48000.0, [][]float64{subnormals})
	if err != nil {
		t.Fatal(err)
	}
	for _, v := range blk.Samples() {
		if math.Float64bits(v) != 0 {
			t.Fatalf("AudioBlock preserved non-zero subnormal %e", v)
		}
	}

	// Out-of-range domain checks
	if _, err := DBToLinear(MinGainDB - 0.1); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("DBToLinear below min")
	}
	if _, err := DBToLinear(MaxGainDB + 0.1); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("DBToLinear above max")
	}
	if _, _, err := ConstantPowerGains(-1.001); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("pan below -1")
	}
	if _, _, err := ConstantPowerGains(1.001); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("pan above +1")
	}
	if _, err := ValidateGainLinear(MaxGainLinear + 1.0); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("gain above max")
	}
	if _, err := LinearToDB(0.0); !errors.Is(err, ErrZeroDivision) {
		t.Fatal("LinearToDB(0)")
	}
	if _, err := ValidateChannels(-1); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("negative channels")
	}
	if _, err := ValidateFrames(-1); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("negative frames")
	}
	if _, err := ValidateStripCount(-1); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("negative strips")
	}
	if _, err := ValidateSendCount(-1); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("negative sends")
	}
	if _, err := ValidateAutomationPoints(-1); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("negative auto points")
	}
	if _, err := CheckBusEdge(-1, 2); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("negative bus edge")
	}

	// Limiter config domain checks
	for _, mutate := range []func(*SafetyLimiterConfig){
		func(c *SafetyLimiterConfig) { c.CeilingLinear = 0.0 },
		func(c *SafetyLimiterConfig) { c.CeilingLinear = 1.1 },
		func(c *SafetyLimiterConfig) { c.LookaheadSeconds = -0.001 },
		func(c *SafetyLimiterConfig) { c.LookaheadSeconds = MaxLookaheadSeconds + 0.001 },
		func(c *SafetyLimiterConfig) { c.ReleaseSeconds = MinReleaseSeconds * 0.5 },
		func(c *SafetyLimiterConfig) { c.ReleaseSeconds = MaxReleaseSeconds + 1.0 },
	} {
		c := DefaultSafetyLimiterConfig()
		mutate(&c)
		if _, err := NewSafetyLimiter(2, 48000.0, c); !errors.Is(err, ErrOutOfRange) {
			t.Fatalf("expected ErrOutOfRange for limiter config %+v, got %v", c, err)
		}
	}

	// Non-monotonic automation & invalid curves & dt==0 & extreme values
	badPts := []AutomationPoint{
		{TimeSeconds: 1.0, Value: 0.0, Curve: CurveLinear},
		{TimeSeconds: 0.999, Value: 1.0, Curve: CurveLinear},
	}
	if _, err := AutomationLaneFromPoints(0.0, badPts); !errors.Is(err, ErrNonMonotonicTime) {
		t.Fatalf("expected ErrNonMonotonicTime, got %v", err)
	}
	if _, err := AutomationLaneFromPoints(0.0, []AutomationPoint{{TimeSeconds: 0, Value: 0, Curve: AutomationCurve(99)}}); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("invalid curve should fail")
	}
	if _, err := AutomationLaneFromPoints(0.0, []AutomationPoint{{TimeSeconds: MaxAutomationSeconds + 1, Value: 0, Curve: CurveLinear}}); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("timestamp > MaxAutomationSeconds should fail")
	}
	laneEq, err := AutomationLaneFromPoints(0.0, []AutomationPoint{
		{TimeSeconds: 0.5, Value: 0.2, Curve: CurveLinear},
		{TimeSeconds: 0.5, Value: 0.8, Curve: CurveExponential},
		{TimeSeconds: 1.0, Value: 1.0, Curve: CurveLinear},
	})
	if err != nil {
		t.Fatal(err)
	}
	if v, err := laneEq.ValueAtTime(0.5); err != nil || math.Abs(v-0.8) >= 1e-12 {
		t.Fatalf("equal timestamp ValueAtTime = %g, %v", v, err)
	}
	if err := laneEq.AddPoint(AutomationPoint{TimeSeconds: 0.1, Value: 0, Curve: CurveLinear}); !errors.Is(err, ErrNonMonotonicTime) {
		t.Fatal("AddPoint non-monotonic should fail")
	}

	laneExt, err := AutomationLaneFromPoints(0.0, []AutomationPoint{
		{TimeSeconds: 0.0, Value: -math.MaxFloat64, Curve: CurveLinear},
		{TimeSeconds: 1.0, Value: math.MaxFloat64, Curve: CurveLinear},
	})
	if err != nil {
		t.Fatal(err)
	}
	if mid, err := laneExt.ValueAtTime(0.5); err != nil || !isFinite64(mid) {
		t.Fatalf("extreme automation midpoint failed: %g, %v", mid, err)
	}

	// Overflow-safe RMS on 1e200
	big, err := AudioBlockFromChannels(48000.0, [][]float64{{1.0e200, -1.0e200}})
	if err != nil {
		t.Fatal(err)
	}
	bigSnap, err := MeasureBlock(big)
	if err != nil || !isFinite64(bigSnap.RMS) || math.Abs(bigSnap.RMS-1.0e200)/1.0e200 >= 1e-12 {
		t.Fatalf("big RMS failed: %+v, %v", bigSnap, err)
	}
	// Silence MeterSnapshot floors at MinGainDB
	silence, _ := NewAudioBlock(1, 4, 48000.0)
	silSnap, err := MeasureBlock(silence)
	if err != nil || silSnap.SamplePeakDBFS != MinGainDB || silSnap.TruePeakDBFS != MinGainDB {
		t.Fatalf("silence dBFS mismatch: %+v", silSnap)
	}

	// CWE-681 narrowing checks
	if f, err := F64ToF32Finite(1.0e300); err != nil || f != math.MaxFloat32 {
		t.Fatalf("F64ToF32Finite(+1e300) = %g, %v", f, err)
	}
	if f, err := F64ToF32Finite(-1.0e300); err != nil || f != -math.MaxFloat32 {
		t.Fatalf("F64ToF32Finite(-1e300) = %g, %v", f, err)
	}
	if f, err := F64ToF32Audio(10.0); err != nil || f != 1.0 {
		t.Fatalf("F64ToF32Audio(10) = %g, %v", f, err)
	}
	if f, err := F64ToF32Audio(-10.0); err != nil || f != -1.0 {
		t.Fatalf("F64ToF32Audio(-10) = %g, %v", f, err)
	}
	if f, err := F64ToF32Audio(math.Copysign(0, -1)); err != nil || math.Float32bits(f) != 0 {
		t.Fatalf("F64ToF32Audio(-0.0) = %g, %v", f, err)
	}
	if i, err := F64ToI16PCM(100.0); err != nil || i != math.MaxInt16 {
		t.Fatalf("F64ToI16PCM(100) = %d, %v", i, err)
	}
	if i, err := F64ToI16PCM(-100.0); err != nil || i != math.MinInt16 {
		t.Fatalf("F64ToI16PCM(-100) = %d, %v", i, err)
	}
	if i, err := F64ToI16PCM(-1.0); err != nil || i != -32768 {
		t.Fatalf("F64ToI16PCM(-1) = %d, %v", i, err)
	}

	// CWE-400 capacity limits in mixer and automation
	if _, err := NewStudioMixer(2, 16, 48000.0, MaxBuses+1); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("MaxBuses+1 should fail")
	}
	mixerCap, _ := NewStudioMixer(1, 4, 48000.0, 2)
	for i := 0; i < MaxStrips; i++ {
		st, _ := NewChannelStrip(0)
		if _, err := mixerCap.AddStrip(st); err != nil {
			t.Fatal(err)
		}
	}
	extraStrip, _ := NewChannelStrip(0)
	if _, err := mixerCap.AddStrip(extraStrip); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("MaxStrips+1 should fail")
	}

	mixerSends, _ := NewStudioMixer(2, 4, 48000.0, 2)
	for i := 0; i < MaxStrips; i++ {
		st, _ := NewChannelStrip(0)
		sA, _ := NewAuxSend(1, 0.25, false)
		sB, _ := NewAuxSend(1, 0.25, true)
		_ = st.AddSend(sA)
		_ = st.AddSend(sB)
		if _, err := mixerSends.AddStrip(st); err != nil {
			t.Fatal(err)
		}
	}
	if mixerSends.TotalSends() != MaxSends {
		t.Fatalf("TotalSends = %d, want %d", mixerSends.TotalSends(), MaxSends)
	}
	extraSend, _ := NewAuxSend(1, 0.1, false)
	if err := mixerSends.AddStripSend(0, extraSend); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("MaxSends+1 strip send should fail")
	}
	extraBusSend, _ := NewAuxSend(0, 0.1, false)
	if err := mixerSends.AddBusSend(1, extraBusSend); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("MaxSends+1 bus send should fail")
	}

	pts := make([]AutomationPoint, MaxAutomationPoints)
	for i := range pts {
		pts[i] = AutomationPoint{TimeSeconds: float64(i) * 0.001, Value: 0.5, Curve: CurveLinear}
	}
	laneFull, err := AutomationLaneFromPoints(0.0, pts)
	if err != nil {
		t.Fatal(err)
	}
	if err := laneFull.AddPoint(AutomationPoint{TimeSeconds: 100.0, Value: 1.0, Curve: CurveLinear}); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("MaxAutomationPoints+1 should fail")
	}

	// CWE-674 iterative 32-bus chain + cycle rejections
	chain, _ := NewStudioMixer(2, 4, 48000.0, MaxBuses)
	for b := 1; b < MaxBuses; b++ {
		if err := chain.SetBusParent(b, true, b-1); err != nil {
			t.Fatal(err)
		}
	}
	if err := chain.SetBusParent(5, true, 5); !errors.Is(err, ErrCycleDetected) {
		t.Fatal("self parent cycle should fail")
	}
	selfSend, _ := NewAuxSend(5, 0.5, false)
	if err := chain.AddBusSend(5, selfSend); !errors.Is(err, ErrCycleDetected) {
		t.Fatal("self bus send cycle should fail")
	}
	backSend, _ := NewAuxSend(10, 0.5, true)
	if err := chain.AddBusSend(1, backSend); !errors.Is(err, ErrCycleDetected) {
		t.Fatal("multi-hop bus send cycle should fail")
	}
	deepStrip, _ := NewChannelStrip(MaxBuses - 1)
	_ = deepStrip.SetPan(-1.0)
	_, _ = chain.AddStrip(deepStrip)
	deepIn, _ := AudioBlockFromChannels(48000.0, [][]float64{{0.5, 0.5, 0.5, 0.5}, {0.5, 0.5, 0.5, 0.5}})
	deepOut, _ := NewAudioBlock(2, 4, 48000.0)
	if err := chain.Process([]*AudioBlock{deepIn}, deepOut); err != nil {
		t.Fatal(err)
	}
	dCh0, _ := deepOut.Channel(0)
	if !(dCh0[0] > 0.0 && isFinite64(dCh0[0])) {
		t.Fatalf("deep chain output invalid: %g", dCh0[0])
	}

	// Atomic error non-mutation checks
	dst, _ := AudioBlockFromChannels(48000.0, [][]float64{{1.0, 2.0}})
	overSrc, _ := AudioBlockFromChannels(48000.0, [][]float64{{1.0, math.MaxFloat64}})
	if err := dst.AccumulateFrom(overSrc, 2.0); !errors.Is(err, ErrNonFiniteOutput) {
		t.Fatalf("expected ErrNonFiniteOutput, got %v", err)
	}
	dstCh0, _ := dst.Channel(0)
	if dstCh0[0] != 1.0 || dstCh0[1] != 2.0 {
		t.Fatal("AccumulateFrom mutated dst on error")
	}

	bTiny, _ := AudioBlockFromChannels(48000.0, [][]float64{{0.5, -0.5}})
	f32Out := []float32{0.77, 0.77, 0.77}
	if err := bTiny.ToInterleavedF32(f32Out); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("ToInterleavedF32 mismatch should fail")
	}
	if f32Out[0] != 0.77 {
		t.Fatal("ToInterleavedF32 mutated output on error")
	}
	i16Out := []int16{1234, 1234, 1234}
	if err := bTiny.ToInterleavedI16(i16Out); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("ToInterleavedI16 mismatch should fail")
	}
	if i16Out[0] != 1234 {
		t.Fatal("ToInterleavedI16 mutated output on error")
	}

	autoOut := []float64{99, 99, 99, 99}
	if err := laneEq.RenderBlock(math.NaN(), 48000.0, autoOut); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("RenderBlock NaN should fail")
	}
	if autoOut[0] != 99 {
		t.Fatal("RenderBlock mutated out on error")
	}

	mixOv, _ := NewStudioMixer(2, 4, 48000.0, 2)
	sOv, _ := NewChannelStrip(0)
	_ = sOv.SetGainLinear(MaxGainLinear)
	_, _ = mixOv.AddStrip(sOv)
	badIn, _ := AudioBlockFromChannels(48000.0, [][]float64{
		{math.MaxFloat64, math.MaxFloat64, math.MaxFloat64, math.MaxFloat64},
		{0, 0, 0, 0},
	})
	masterSnap, _ := AudioBlockFromChannels(48000.0, [][]float64{{0.42, 0.42, 0.42, 0.42}, {-0.42, -0.42, -0.42, -0.42}})
	before := masterSnap.Clone()
	if err := mixOv.Process([]*AudioBlock{badIn}, masterSnap); !errors.Is(err, ErrNonFiniteOutput) {
		t.Fatalf("expected ErrNonFiniteOutput, got %v", err)
	}
	if !masterSnap.Equal(before) {
		t.Fatal("StudioMixer.Process mutated outMaster on error")
	}

	// Lookahead limiter across modes & error paths
	patterns := [][]float64{{0.0, 0.95, 0.95, 0.0}, {0.0, 0.0, 0.95, 0.95}}
	lookaheads := []float64{0.0, 1.0 / 48000.0, 0.002}
	c1, _ := DBToLinear(-1.0)
	for _, ceil := range []float64{1.0, c1} {
		for _, la := range lookaheads {
			for _, pat := range patterns {
				testBlk, _ := AudioBlockFromChannels(48000.0, [][]float64{pat, pat})
				lim, _ := NewSafetyLimiter(2, 48000.0, SafetyLimiterConfig{
					CeilingLinear:    ceil,
					LookaheadSeconds: la,
					ReleaseSeconds:   0.05,
				})
				tel, err := lim.ProcessBlock(testBlk)
				if err != nil {
					t.Fatal(err)
				}
				if tel.InputTruePeak <= 1.0 || tel.OutputPeak > ceil+1e-12 {
					t.Fatalf("limiter telemetry mismatch: %+v", tel)
				}
				post, _ := MeasureBlock(testBlk)
				if post.TruePeak > ceil+1e-9 {
					t.Fatalf("post true_peak %g > ceil %g", post.TruePeak, ceil)
				}
			}
		}
	}

	// Error formatting & nil receiver guards
	errs := []error{
		(*MixerError)(nil),
		&MixerError{Kind: ErrNonFiniteInput, Field: "x"},
		&MixerError{Kind: ErrOutOfRange, Field: "x", Detail: "bad"},
		&MixerError{Kind: ErrZeroDivision, Field: "x"},
		&MixerError{Kind: ErrZeroDimension, Field: "x"},
		&MixerError{Kind: ErrLimitExceeded, Limit: "MAX", Actual: 2, Max: 1},
		&MixerError{Kind: ErrCheckedOverflow, Field: "mul"},
		&MixerError{Kind: ErrDimensionMismatch, Expected: "1", Got: "2"},
		&MixerError{Kind: ErrNonMonotonicTime, Index: 3},
		&MixerError{Kind: ErrCycleDetected, Source: 0, Target: 1},
		&MixerError{Kind: ErrInvalidRouting, Detail: "oob"},
		&MixerError{Kind: ErrNonFiniteOutput},
		&MixerError{Kind: errors.New("custom")},
		&MixerError{},
	}
	for _, e := range errs {
		if e.Error() == "" {
			t.Fatal("empty error string")
		}
	}
	if (*MixerError)(nil).Unwrap() != nil {
		t.Fatal("nil Unwrap should be nil")
	}
	if !strings.Contains((&MixerError{Kind: ErrCycleDetected, Source: 1, Target: 2}).Error(), "1 -> 2") {
		t.Fatal("unexpected cycle error string")
	}
	if err := (*AudioBlock)(nil).Sanitize(); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("nil AudioBlock.Sanitize should fail")
	}
	if _, err := (*AudioBlock)(nil).Channel(0); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("nil AudioBlock.Channel should fail")
	}
	if err := (*ChannelStrip)(nil).SetPan(0); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil ChannelStrip.SetPan should fail")
	}
	if (*ChannelStrip)(nil).Clone() != nil {
		t.Fatal("nil ChannelStrip.Clone should be nil")
	}
	if (*ChannelStrip)(nil).IsAudible(false) {
		t.Fatal("nil ChannelStrip.IsAudible should be false")
	}
	if err := (*AutomationLane)(nil).AddPoint(AutomationPoint{}); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("nil AutomationLane.AddPoint should fail")
	}
	if _, err := (*AutomationLane)(nil).ValueAtTime(0); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("nil AutomationLane.ValueAtTime should fail")
	}
	if err := (*AutomationLane)(nil).RenderBlock(0, 48000, []float64{0}); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("nil AutomationLane.RenderBlock should fail")
	}
	if _, err := MeasureBlock(nil); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("MeasureBlock(nil) should fail")
	}
	if (*SafetyLimiter)(nil).Clone() != nil {
		t.Fatal("nil SafetyLimiter.Clone should be nil")
	}
	if _, err := (*SafetyLimiter)(nil).ProcessBlock(nil); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("nil SafetyLimiter.ProcessBlock should fail")
	}
	if _, err := (*StudioMixer)(nil).ProcessWithBusOutputs(nil); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil StudioMixer.ProcessWithBusOutputs should fail")
	}
}

func TestPBTSplitMix64DawMixer(t *testing.T) {
	rng := newSplitMix64(0xDA02000100020003)
	for iter := 0; iter < 80; iter++ {
		pan := rng.bipolar()
		l, r, err := ConstantPowerGains(pan)
		if err != nil {
			t.Fatal(err)
		}
		assertHygienic(t, l, 0.0, 1.0)
		assertHygienic(t, r, 0.0, 1.0)
		if math.Abs(l*l+r*r-1.0) >= 1e-12 {
			t.Fatalf("pan energy mismatch: %g", l*l+r*r)
		}

		ch := 1 + int(rng.bounded(MaxChannels))
		frames := 1 + int(rng.bounded(64))
		raw := make([]float64, ch*frames)
		for i := range raw {
			raw[i] = rng.bipolar()
		}
		blk, err := AudioBlockFromInterleavedF64(ch, frames, 48000.0, raw)
		if err != nil {
			t.Fatal(err)
		}
		out64 := make([]float64, ch*frames)
		if err := blk.ToInterleavedF64(out64); err != nil {
			t.Fatal(err)
		}
		for _, s := range out64 {
			assertHygienic(t, s, -1.0, 1.0)
		}
		out16 := make([]int16, ch*frames)
		if err := blk.ToInterleavedI16(out16); err != nil {
			t.Fatal(err)
		}
		out32 := make([]float32, ch*frames)
		if err := blk.ToInterleavedF32(out32); err != nil {
			t.Fatal(err)
		}
		for _, s := range out32 {
			if !isFinite32(s) || s < -1.0 || s > 1.0 {
				t.Fatalf("out32 sample invalid: %g", s)
			}
		}
	}

	// StudioMixer acyclic DAGs + cycle rejection
	rngDag := newSplitMix64(0xDA02111122223333)
	for iter := 0; iter < 50; iter++ {
		busCount := 3 + int(rngDag.bounded(12))
		ch := 1 + int(rngDag.bounded(4))
		frames := 8 + int(rngDag.bounded(32))
		mixer, err := NewStudioMixer(ch, frames, 48000.0, busCount)
		if err != nil {
			t.Fatal(err)
		}
		for b := 1; b < busCount; b++ {
			parent := int(rngDag.bounded(uint64(b)))
			if err := mixer.SetBusParent(b, true, parent); err != nil {
				t.Fatal(err)
			}
			if b >= 2 && rngDag.bounded(2) == 0 {
				auxDst := int(rngDag.bounded(uint64(b)))
				if auxDst != b {
					send, _ := NewAuxSend(auxDst, rngDag.unit()*0.5, rngDag.bounded(2) == 0)
					if err := mixer.AddBusSend(b, send); err != nil {
						t.Fatal(err)
					}
				}
			}
		}
		stripCount := 1 + int(rngDag.bounded(8))
		inputs := make([]*AudioBlock, 0, stripCount)
		for i := 0; i < stripCount; i++ {
			target := int(rngDag.bounded(uint64(busCount)))
			st, _ := NewChannelStrip(target)
			_ = st.SetGainLinear(rngDag.unit() * 2.0)
			_ = st.SetPan(rngDag.bipolar())
			st.SetMute(rngDag.bounded(4) == 0)
			st.SetPolarityInvert(rngDag.bounded(2) == 0)
			if busCount >= 2 && rngDag.bounded(2) == 0 {
				sb := int(rngDag.bounded(uint64(busCount)))
				send, _ := NewAuxSend(sb, rngDag.unit(), rngDag.bounded(2) == 0)
				_ = st.AddSend(send)
			}
			if _, err := mixer.AddStrip(st); err != nil {
				t.Fatal(err)
			}
			data := make([]float64, ch*frames)
			for j := range data {
				data[j] = rngDag.bipolar()
			}
			blk, err := AudioBlockFromInterleavedF64(ch, frames, 48000.0, data)
			if err != nil {
				t.Fatal(err)
			}
			inputs = append(inputs, blk)
		}
		if rngDag.bounded(2) == 0 {
			soloIdx := int(rngDag.bounded(uint64(stripCount)))
			_ = mixer.SetStripSolo(soloIdx, true, SoloMulti)
		}
		master, _ := NewAudioBlock(ch, frames, 48000.0)
		if err := mixer.Process(inputs, master); err != nil {
			t.Fatal(err)
		}
		for _, s := range master.Samples() {
			assertHygienic(t, s, -1.0e6, 1.0e6)
		}
		if err := mixer.SetBusParent(0, true, busCount-1); !errors.Is(err, ErrCycleDetected) {
			t.Fatalf("expected cycle error, got %v", err)
		}
	}

	// AutomationLane PBT
	rngAuto := newSplitMix64(0xDA02444455556666)
	curves := []AutomationCurve{CurveStep, CurveLinear, CurveExponential}
	for iter := 0; iter < 60; iter++ {
		count := 2 + int(rngAuto.bounded(24))
		pts := make([]AutomationPoint, 0, count)
		tSec := 0.0
		lo := math.Inf(1)
		hi := math.Inf(-1)
		for i := 0; i < count; i++ {
			if i > 0 {
				tSec += 0.005 + rngAuto.unit()*0.1
			}
			val := rngAuto.bipolar() * 24.0
			if val < lo {
				lo = val
			}
			if val > hi {
				hi = val
			}
			pts = append(pts, AutomationPoint{
				TimeSeconds: tSec,
				Value:       val,
				Curve:       curves[rngAuto.bounded(3)],
			})
		}
		lane, err := AutomationLaneFromPoints(0.0, pts)
		if err != nil {
			t.Fatal(err)
		}
		buf := make([]float64, 128)
		if err := lane.RenderBlock(0.0, 400.0, buf); err != nil {
			t.Fatal(err)
		}
		for _, v := range buf {
			assertHygienic(t, v, lo-1e-12, hi+1e-12)
		}
	}

	// Limiter & Meter PBT
	rngLim := newSplitMix64(0xDA02777788889999)
	for iter := 0; iter < 60; iter++ {
		ch := 1 + int(rngLim.bounded(6))
		frames := 16 + int(rngLim.bounded(128))
		sr := 8000.0 + rngLim.unit()*88000.0
		ceilDB := -18.0 + rngLim.unit()*18.0
		ceil, _ := DBToLinear(ceilDB)
		la := 0.0
		if rngLim.bounded(2) == 1 {
			la = rngLim.unit() * 0.01
		}
		raw := make([]float64, ch*frames)
		for i := range raw {
			raw[i] = rngLim.bipolar() * 4.0
		}
		blk, _ := AudioBlockFromInterleavedF64(ch, frames, sr, raw)
		pre, err := MeasureBlock(blk)
		if err != nil {
			t.Fatal(err)
		}
		if pre.TruePeak < pre.SamplePeak || pre.RMS < 0 || pre.RMS > pre.SamplePeak+1e-12 {
			t.Fatalf("pre meter invariant failed: %+v", pre)
		}
		lim, _ := NewSafetyLimiter(ch, sr, SafetyLimiterConfig{
			CeilingLinear:    ceil,
			LookaheadSeconds: la,
			ReleaseSeconds:   0.01 + rngLim.unit()*0.2,
		})
		tel, err := lim.ProcessBlock(blk)
		if err != nil {
			t.Fatal(err)
		}
		if tel.OutputPeak > ceil+1e-12 {
			t.Fatalf("outputPeak %g > ceil %g", tel.OutputPeak, ceil)
		}
		for _, s := range blk.Samples() {
			assertHygienic(t, s, -ceil-1e-12, ceil+1e-12)
		}
		post, err := MeasureBlock(blk)
		if err != nil {
			t.Fatal(err)
		}
		if post.TruePeak > ceil+1e-9 {
			t.Fatalf("post true_peak %g > ceil %g", post.TruePeak, ceil)
		}
	}
}

func TestConcurrentMixerPipelinesRaceFree(t *testing.T) {
	const workers = 8
	t.Run("workers", func(t *testing.T) {
		for w := 0; w < workers; w++ {
			id := w
			t.Run(fmt.Sprintf("worker_%d", id), func(t *testing.T) {
				t.Parallel()
				mixer, err := NewStudioMixer(2, 32, 48000.0, 3)
				if err != nil {
					t.Fatalf("worker %d NewStudioMixer: %v", id, err)
				}
				if err := mixer.SetBusParent(2, true, 1); err != nil {
					t.Fatalf("worker %d SetBusParent: %v", id, err)
				}
				cfg := DefaultSafetyLimiterConfig()
				cfg.CeilingLinear = 0.85
				if err := mixer.SetBusLimiter(0, &cfg); err != nil {
					t.Fatalf("worker %d SetBusLimiter: %v", id, err)
				}
				st, _ := NewChannelStrip(2)
				_ = st.SetGainDB(-1.5)
				_ = st.SetPan(float64(id%3-1) * 0.5)
				send, _ := NewAuxSend(1, 0.3, id%2 == 0)
				_ = st.AddSend(send)
				if _, err := mixer.AddStrip(st); err != nil {
					t.Fatalf("worker %d AddStrip: %v", id, err)
				}

				raw := make([]float64, 64)
				for i := range raw {
					raw[i] = math.Sin(float64(i+id) * 0.15)
				}
				in, err := AudioBlockFromInterleavedF64(2, 32, 48000.0, raw)
				if err != nil {
					t.Fatalf("worker %d AudioBlockFromInterleavedF64: %v", id, err)
				}
				out, _ := NewAudioBlock(2, 32, 48000.0)
				if err := mixer.Process([]*AudioBlock{in}, out); err != nil {
					t.Fatalf("worker %d Process: %v", id, err)
				}
				if _, err := MeasureBlock(out); err != nil {
					t.Fatalf("worker %d MeasureBlock: %v", id, err)
				}
				lane, _ := AutomationLaneFromPoints(0, []AutomationPoint{
					{TimeSeconds: 0.0, Value: 0.0, Curve: CurveLinear},
					{TimeSeconds: 0.01, Value: 1.0, Curve: CurveExponential},
				})
				buf := make([]float64, 32)
				if err := lane.RenderBlock(0.0, 48000.0, buf); err != nil {
					t.Fatalf("worker %d RenderBlock: %v", id, err)
				}
			})
		}
	})
}

func TestMixerCoverageAndDefensiveEdges(t *testing.T) {
	// AudioBlock defensive paths
	if _, err := AudioBlockFromChannels(48000.0, [][]float64{{1, 2}, {1}}); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("mismatched channel lengths should fail")
	}
	if _, err := AudioBlockFromInterleavedF64(2, 2, 48000.0, []float64{1, 2, 3}); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("interleaved f64 length mismatch should fail")
	}
	if _, err := AudioBlockFromInterleavedF32(2, 2, 48000.0, []float32{1, 2, 3}); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("interleaved f32 length mismatch should fail")
	}
	b1, _ := AudioBlockFromChannels(48000.0, [][]float64{{0.5, -0.5}, {0.25, -0.25}})
	b2, _ := AudioBlockFromChannels(44100.0, [][]float64{{0.5, -0.5}, {0.25, -0.25}})
	b3, _ := AudioBlockFromChannels(48000.0, [][]float64{{0.5, -0.4}, {0.25, -0.25}})
	b4, _ := AudioBlockFromChannels(48000.0, [][]float64{{0.5, -0.5}})
	if b1.Equal(b2) || b1.Equal(b3) || b1.Equal(b4) {
		t.Fatal("Equal should reject differing blocks")
	}
	if _, err := b1.Channel(-1); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("negative channel should fail")
	}
	if _, err := b1.Channel(2); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("oob channel should fail")
	}
	if err := b1.CheckCompatible(nil); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("nil CheckCompatible should fail")
	}
	if err := b1.CheckCompatible(b2); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("rate mismatch CheckCompatible should fail")
	}
	if err := b1.CheckCompatible(b4); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("channel mismatch CheckCompatible should fail")
	}
	if err := b1.CopyFrom(b4); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("CopyFrom mismatch should fail")
	}
	if err := b1.ToInterleavedF64(make([]float64, 1)); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("ToInterleavedF64 mismatch should fail")
	}
	if err := b1.ToInterleavedF32Finite(make([]float32, 1)); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("ToInterleavedF32Finite mismatch should fail")
	}
	// Inject NaN via Samples() view to test defensive non-finite guards
	bCorrupt := b1.Clone()
	bCorrupt.Samples()[0] = math.NaN()
	if err := bCorrupt.Sanitize(); !errors.Is(err, ErrNonFiniteOutput) {
		t.Fatal("Sanitize NaN should fail")
	}
	if err := b1.CopyFrom(bCorrupt); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("CopyFrom NaN should fail")
	}
	if err := bCorrupt.ToInterleavedF64(make([]float64, 4)); !errors.Is(err, ErrNonFiniteOutput) {
		t.Fatal("ToInterleavedF64 NaN should fail")
	}
	if err := bCorrupt.ToInterleavedF32(make([]float32, 4)); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("ToInterleavedF32 NaN should fail")
	}
	if err := bCorrupt.ToInterleavedF32Finite(make([]float32, 4)); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("ToInterleavedF32Finite NaN should fail")
	}
	if err := bCorrupt.ToInterleavedI16(make([]int16, 4)); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("ToInterleavedI16 NaN should fail")
	}
	if err := (*AudioBlock)(nil).ToInterleavedF64(nil); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("nil ToInterleavedF64 should fail")
	}
	if err := (*AudioBlock)(nil).ToInterleavedF32(nil); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("nil ToInterleavedF32 should fail")
	}
	if err := (*AudioBlock)(nil).ToInterleavedF32Finite(nil); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("nil ToInterleavedF32Finite should fail")
	}
	if err := (*AudioBlock)(nil).ToInterleavedI16(nil); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("nil ToInterleavedI16 should fail")
	}

	// ChannelStrip & AuxSend defensive paths
	if _, err := NewAuxSend(-1, 0.5, false); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("negative bus in NewAuxSend should fail")
	}
	if _, err := NewAuxSendDB(0, math.NaN(), false); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("NaN dB in NewAuxSendDB should fail")
	}
	if _, err := NewChannelStrip(MaxBuses); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("oob target bus in NewChannelStrip should fail")
	}
	st, _ := NewChannelStrip(0)
	if err := st.SetTargetBus(1); err != nil || st.TargetBus() != 1 {
		t.Fatal("SetTargetBus failed")
	}
	if err := st.SetTargetBus(MaxBuses); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("oob SetTargetBus should fail")
	}
	if err := st.SetGainLinear(math.NaN()); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("SetGainLinear NaN should fail")
	}
	if err := st.SetGainDB(math.NaN()); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("SetGainDB NaN should fail")
	}
	if err := st.SetPan(2.0); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("SetPan oob should fail")
	}
	for i := 0; i < MaxSends; i++ {
		s, _ := NewAuxSend(0, 0.1, false)
		if err := st.AddSend(s); err != nil {
			t.Fatal(err)
		}
	}
	if err := st.AddSend(AuxSend{BusIndex: 0, LevelLinear: 0.1}); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("strip AddSend > MaxSends should fail")
	}
	if err := (*ChannelStrip)(nil).SetGainLinear(1); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil strip SetGainLinear")
	}
	if err := (*ChannelStrip)(nil).SetGainDB(0); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil strip SetGainDB")
	}
	if err := (*ChannelStrip)(nil).SetTargetBus(0); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil strip SetTargetBus")
	}
	if err := (*ChannelStrip)(nil).AddSend(AuxSend{}); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil strip AddSend")
	}
	if err := (*ChannelStrip)(nil).ProcessInto(b1, false, b1); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil strip ProcessInto")
	}
	if err := st.ProcessInto(bCorrupt, false, b1.Clone()); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("ProcessInto corrupt input should fail")
	}
	stMax, _ := NewChannelStrip(0)
	_ = stMax.SetGainLinear(MaxGainLinear)
	bMax, _ := AudioBlockFromChannels(48000.0, [][]float64{{math.MaxFloat64, 0}, {0, 0}})
	if err := stMax.ProcessInto(bMax, false, b1.Clone()); !errors.Is(err, ErrNonFiniteOutput) {
		t.Fatal("ProcessInto overflow should fail")
	}

	// StudioMixer strip & bus setters, getters, and error paths
	mix, err := NewStudioMixer(2, 2, 48000.0, 3)
	if err != nil {
		t.Fatal(err)
	}
	st0, _ := NewChannelStrip(1)
	if _, err := mix.AddStrip(st0); err != nil {
		t.Fatal(err)
	}
	if got, err := mix.Strip(0); err != nil || got.TargetBus() != 1 {
		t.Fatal("Strip(0) failed")
	}
	if err := mix.SetStripGainLinear(0, 0.75); err != nil {
		t.Fatal(err)
	}
	if err := mix.SetStripGainDB(0, -3.0); err != nil {
		t.Fatal(err)
	}
	if err := mix.SetStripMute(0, false); err != nil {
		t.Fatal(err)
	}
	if err := mix.SetStripPolarityInvert(0, true); err != nil {
		t.Fatal(err)
	}
	if err := mix.SetStripPan(0, -0.25); err != nil {
		t.Fatal(err)
	}
	if err := mix.SetStripTargetBus(0, 2); err != nil {
		t.Fatal(err)
	}
	if err := mix.SetStripTargetBus(0, 99); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("SetStripTargetBus oob should fail")
	}
	if err := mix.SetStripSolo(99, true, SoloMulti); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("SetStripSolo oob should fail")
	}
	if _, err := mix.Strip(99); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("Strip oob should fail")
	}

	// Bus getters & edge settings (-1, +1 pan, mute, limiter clone)
	_ = mix.SetBusGainLinear(1, 0.9)
	_ = mix.SetBusGainDB(2, -6.0)
	_ = mix.SetBusPan(1, -1.0)
	_ = mix.SetBusPan(2, 1.0)
	_ = mix.SetBusMute(2, true)
	cfg := DefaultSafetyLimiterConfig()
	if err := mix.SetBusLimiter(1, &cfg); err != nil {
		t.Fatal(err)
	}
	buses := mix.Buses()
	if buses[1].GainLinear() != 0.9 || buses[1].IsMuted() || buses[1].IsPolarityInverted() || buses[1].Pan() != -1.0 || buses[1].Limiter() == nil {
		t.Fatal("bus 1 getters mismatch")
	}
	if !buses[2].IsMuted() || buses[2].Pan() != 1.0 {
		t.Fatal("bus 2 getters mismatch")
	}

	// Process muted & panned buses + ProcessWithBusOutputs error paths
	inBlk, _ := AudioBlockFromChannels(48000.0, [][]float64{{0.5, -0.5}, {0.5, -0.5}})
	outBlk, _ := NewAudioBlock(2, 2, 48000.0)
	if err := mix.Process([]*AudioBlock{inBlk}, outBlk); err != nil {
		t.Fatal(err)
	}
	if _, err := mix.ProcessWithBusOutputs(nil); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("wrong strip count should fail")
	}
	if _, err := mix.ProcessWithBusOutputs([]*AudioBlock{b2}); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("wrong sample rate input should fail")
	}
	if _, err := mix.ProcessWithBusOutputs([]*AudioBlock{bCorrupt}); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("corrupt strip input should fail")
	}
	if err := mix.Process([]*AudioBlock{inBlk}, b4); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("wrong outMaster geometry should fail")
	}

	// Nil StudioMixer guards
	var nilMix *StudioMixer
	if _, err := nilMix.AddStrip(st0); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer AddStrip")
	}
	if _, err := nilMix.Strip(0); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer Strip")
	}
	if err := nilMix.SetStripGainLinear(0, 1); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetStripGainLinear")
	}
	if err := nilMix.SetStripGainDB(0, 0); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetStripGainDB")
	}
	if err := nilMix.SetStripMute(0, false); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetStripMute")
	}
	if err := nilMix.SetStripPolarityInvert(0, false); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetStripPolarityInvert")
	}
	if err := nilMix.SetStripPan(0, 0); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetStripPan")
	}
	if err := nilMix.SetStripTargetBus(0, 0); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetStripTargetBus")
	}
	if err := nilMix.AddStripSend(0, AuxSend{}); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer AddStripSend")
	}
	if err := nilMix.SetStripSolo(0, true, SoloMulti); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetStripSolo")
	}
	if err := nilMix.SetBusGainLinear(0, 1); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetBusGainLinear")
	}
	if err := nilMix.SetBusGainDB(0, 0); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetBusGainDB")
	}
	if err := nilMix.SetBusMute(0, false); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetBusMute")
	}
	if err := nilMix.SetBusPolarityInvert(0, false); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetBusPolarityInvert")
	}
	if err := nilMix.SetBusPan(0, 0); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetBusPan")
	}
	if err := nilMix.SetBusLimiter(0, nil); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetBusLimiter")
	}
	if err := nilMix.SetBusParent(0, false, 0); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer SetBusParent")
	}
	if err := nilMix.AddBusSend(0, AuxSend{}); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer AddBusSend")
	}
	if err := nilMix.Process(nil, nil); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("nil mixer Process")
	}

	// SafetyLimiter Reset with lookahead + ProcessBlock mismatches + gainDeque resize
	laLim, _ := NewSafetyLimiter(2, 48000.0, DefaultSafetyLimiterConfig())
	laBlk, _ := AudioBlockFromChannels(48000.0, [][]float64{{0.9, 0.9, 0.9}, {0.9, 0.9, 0.9}})
	if _, err := laLim.ProcessBlock(laBlk); err != nil {
		t.Fatal(err)
	}
	laLim.Reset()
	if _, err := laLim.ProcessBlock(b4); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("limiter channel mismatch should fail")
	}
	if _, err := laLim.ProcessBlock(b2); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("limiter rate mismatch should fail")
	}
	if _, err := laLim.ProcessBlock(bCorrupt); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("limiter corrupt block should fail")
	}

	dq := newGainDeque(2)
	dq.popFront()
	dq.popBack()
	dq.pushBack(gainWindowEntry{idx: 1, gain: 0.5})
	dq.pushBack(gainWindowEntry{idx: 2, gain: 0.6})
	dq.pushBack(gainWindowEntry{idx: 3, gain: 0.7})
	if f, ok := dq.front(); !ok || f.idx != 1 {
		t.Fatalf("gainDeque resize front mismatch: %+v, %v", f, ok)
	}

	// AutomationLane getters & edge paths
	lane, _ := AutomationLaneFromPoints(1.0, []AutomationPoint{
		{TimeSeconds: 0.0, Value: 1.0, Curve: CurveLinear},
		{TimeSeconds: 1.0, Value: 1.0, Curve: CurveStep},
		{TimeSeconds: 2.0, Value: 2.0, Curve: CurveStep},
	})
	if lane.DefaultValue() != 1.0 || len(lane.Points()) != 3 {
		t.Fatal("AutomationLane getters mismatch")
	}
	if v, err := lane.ValueAtTime(0.5); err != nil || v != 1.0 {
		t.Fatalf("equal value segment got %g, %v", v, err)
	}
	if err := lane.RenderBlock(0.0, 0.0, []float64{0}); !errors.Is(err, ErrZeroDivision) {
		t.Fatal("RenderBlock 0 Hz should fail")
	}
	if err := lane.RenderBlock(0.0, 48000.0, nil); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("RenderBlock empty out should fail")
	}
	if (*AutomationLane)(nil).DefaultValue() != 0 || (*AutomationLane)(nil).Points() != nil {
		t.Fatal("nil AutomationLane getters mismatch")
	}
	if _, err := AutomationLaneFromPoints(0.0, make([]AutomationPoint, MaxAutomationPoints+1)); !errors.Is(err, ErrLimitExceeded) {
		t.Fatal("AutomationLaneFromPoints > MaxAutomationPoints should fail")
	}
	if _, err := interpolateSegment(0.0, 1.0, 0.5, AutomationCurve(99)); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("interpolateSegment invalid curve should fail")
	}

	// Additional error branches for NewStudioMixer, AddStrip, applyBusStage, constrainTruePeakGain
	if _, err := NewStudioMixer(0, 4, 48000.0, 2); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("NewStudioMixer 0 channels should fail")
	}
	if _, err := NewStudioMixer(2, 4, 0.0, 2); !errors.Is(err, ErrZeroDivision) {
		t.Fatal("NewStudioMixer 0 Hz should fail")
	}
	badTargetStrip, _ := NewChannelStrip(10)
	if _, err := mix.AddStrip(badTargetStrip); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("AddStrip invalid targetBus should fail")
	}
	badSendStrip, _ := NewChannelStrip(0)
	_ = badSendStrip.AddSend(AuxSend{BusIndex: 10, LevelLinear: 0.5})
	if _, err := mix.AddStrip(badSendStrip); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("AddStrip invalid sendBus should fail")
	}
	if err := mix.AddStripSend(0, AuxSend{BusIndex: 10, LevelLinear: 0.5}); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("AddStripSend invalid bus should fail")
	}
	if err := mix.SetBusGainLinear(99, 1.0); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("SetBusGainLinear oob should fail")
	}
	if err := mix.SetBusGainLinear(0, math.NaN()); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("SetBusGainLinear NaN should fail")
	}
	if err := mix.SetBusGainDB(0, math.NaN()); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("SetBusGainDB NaN should fail")
	}
	if err := mix.SetBusPan(0, math.NaN()); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("SetBusPan NaN should fail")
	}
	if err := mix.SetBusParent(0, true, 99); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("SetBusParent invalid parent should fail")
	}
	if err := mix.AddBusSend(99, AuxSend{BusIndex: 0, LevelLinear: 0.1}); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("AddBusSend invalid source should fail")
	}
	if err := mix.AddBusSend(0, AuxSend{BusIndex: 99, LevelLinear: 0.1}); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("AddBusSend invalid dest should fail")
	}
	if _, _, err := busBalanceGains(math.NaN()); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("busBalanceGains NaN should fail")
	}
	// applyBusStage overflow
	busOvMix, _ := NewStudioMixer(2, 2, 48000.0, 2)
	_ = busOvMix.SetBusGainLinear(0, MaxGainLinear)
	stBusOv, _ := NewChannelStrip(0)
	_, _ = busOvMix.AddStrip(stBusOv)
	ovIn, _ := AudioBlockFromChannels(48000.0, [][]float64{{math.MaxFloat64, 0}, {0, 0}})
	if _, err := busOvMix.ProcessWithBusOutputs([]*AudioBlock{ovIn}); !errors.Is(err, ErrNonFiniteOutput) {
		t.Fatal("applyBusStage overflow should fail")
	}
	// constrainTruePeakGain branches
	if g := constrainTruePeakGain(2.0, 1.0, 1.0); g != 0.0 {
		t.Fatalf("constrainTruePeakGain |a|>ceiling got %g", g)
	}
	if g := constrainTruePeakGain(0.5, -1.0, 1.0); g != 1.0 {
		t.Fatalf("constrainTruePeakGain negative b got %g", g)
	}
	if g := constrainTruePeakGain(0.5, 0.0, 1.0); g != 1.0 {
		t.Fatalf("constrainTruePeakGain b==0 got %g", g)
	}
	// AudioBlock AccumulateFrom invalid gain & non-finite dst
	if err := b1.AccumulateFrom(b1, math.NaN()); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("AccumulateFrom NaN gain should fail")
	}
	if err := bCorrupt.AccumulateFrom(b1, 1.0); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("AccumulateFrom NaN dst should fail")
	}
	if _, err := NewAudioBlock(1, 1, 0.0); !errors.Is(err, ErrZeroDivision) {
		t.Fatal("NewAudioBlock 0 Hz should fail")
	}
	if _, err := AudioBlockFromChannels(0.0, [][]float64{{1}}); !errors.Is(err, ErrZeroDivision) {
		t.Fatal("AudioBlockFromChannels 0 Hz should fail")
	}
	if _, err := AudioBlockFromInterleavedF64(1, 1, 0.0, []float64{1}); !errors.Is(err, ErrZeroDivision) {
		t.Fatal("AudioBlockFromInterleavedF64 0 Hz should fail")
	}
	if _, err := AudioBlockFromInterleavedF32(1, 1, 0.0, []float32{1}); !errors.Is(err, ErrZeroDivision) {
		t.Fatal("AudioBlockFromInterleavedF32 0 Hz should fail")
	}
	// CheckedSampleCount overflow simulation via negative/limit
	if _, err := CheckedSampleCount(1, 0); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("CheckedSampleCount 0 frames should fail")
	}

	// ProcessWithBusOutputs: strip pre-fader polarity invert, bus pre-fader polarity invert,
	// busBalanceGains(-1.0, +1.0), and accumulation overflow checks
	mPre, _ := NewStudioMixer(2, 2, 48000.0, 3)
	_ = mPre.SetBusPolarityInvert(1, true)
	_ = mPre.SetBusPan(1, -1.0)
	_ = mPre.SetBusPan(2, 1.0)
	_ = mPre.AddBusSend(1, AuxSend{BusIndex: 2, LevelLinear: 0.5, PreFader: true})
	_ = mPre.AddBusSend(1, AuxSend{BusIndex: 0, LevelLinear: 0.5, PreFader: false})
	stPre, _ := NewChannelStrip(1)
	stPre.SetPolarityInvert(true)
	_ = stPre.AddSend(AuxSend{BusIndex: 2, LevelLinear: 0.5, PreFader: true})
	_, _ = mPre.AddStrip(stPre)
	inPre, _ := AudioBlockFromChannels(48000.0, [][]float64{{0.4, 0.2}, {0.4, 0.2}})
	if _, err := mPre.ProcessWithBusOutputs([]*AudioBlock{inPre}); err != nil {
		t.Fatalf("mPre ProcessWithBusOutputs failed: %v", err)
	}

	// Overflow on strip post-fader send & pre-fader send
	mOvSend, _ := NewStudioMixer(1, 2, 48000.0, 2)
	stOvSend, _ := NewChannelStrip(0)
	_ = stOvSend.AddSend(AuxSend{BusIndex: 1, LevelLinear: MaxGainLinear, PreFader: true})
	_, _ = mOvSend.AddStrip(stOvSend)
	inMax1, _ := AudioBlockFromChannels(48000.0, [][]float64{{math.MaxFloat64, 0}})
	if _, err := mOvSend.ProcessWithBusOutputs([]*AudioBlock{inMax1}); !errors.Is(err, ErrNonFiniteOutput) {
		t.Fatal("pre-fader send overflow should fail")
	}
	mOvPost, _ := NewStudioMixer(1, 2, 48000.0, 2)
	stOvPost, _ := NewChannelStrip(0)
	_ = stOvPost.AddSend(AuxSend{BusIndex: 1, LevelLinear: MaxGainLinear, PreFader: false})
	_, _ = mOvPost.AddStrip(stOvPost)
	if _, err := mOvPost.ProcessWithBusOutputs([]*AudioBlock{inMax1}); !errors.Is(err, ErrNonFiniteOutput) {
		t.Fatal("post-fader send overflow should fail")
	}

	// SetBusLimiter invalid config & kahnToposort invalid edges
	badLimCfg := DefaultSafetyLimiterConfig()
	badLimCfg.CeilingLinear = 0.0
	if err := mPre.SetBusLimiter(0, &badLimCfg); !errors.Is(err, ErrOutOfRange) {
		t.Fatal("SetBusLimiter bad config should fail")
	}
	if _, ok := kahnToposort([]Bus{{hasParent: true, parentBus: 5}}); ok {
		t.Fatal("kahnToposort oob parent should fail")
	}
	if _, ok := kahnToposort([]Bus{{sends: []AuxSend{{BusIndex: 5}}}}); ok {
		t.Fatal("kahnToposort oob send should fail")
	}
	if l, r, err := busBalanceGains(-1.0); err != nil || l != 1.0 || r != 0.0 {
		t.Fatalf("busBalanceGains(-1) = %g, %g, %v", l, r, err)
	}
	if l, r, err := busBalanceGains(1.0); err != nil || l != 0.0 || r != 1.0 {
		t.Fatalf("busBalanceGains(+1) = %g, %g, %v", l, r, err)
	}

	// Limiter, Meter, Strip, Automation remaining branches
	if _, err := MeasureBlock(bCorrupt); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("MeasureBlock NaN should fail")
	}
	if _, err := NewSafetyLimiter(0, 48000.0, DefaultSafetyLimiterConfig()); !errors.Is(err, ErrZeroDimension) {
		t.Fatal("NewSafetyLimiter 0 channels should fail")
	}
	if _, err := NewSafetyLimiter(2, 0.0, DefaultSafetyLimiterConfig()); !errors.Is(err, ErrZeroDivision) {
		t.Fatal("NewSafetyLimiter 0 Hz should fail")
	}
	if _, err := NewAuxSend(0, math.NaN(), false); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("NewAuxSend NaN should fail")
	}
	stFresh, _ := NewChannelStrip(0)
	if err := stFresh.AddSend(AuxSend{BusIndex: 0, LevelLinear: math.NaN()}); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("strip.AddSend NaN should fail")
	}
	if err := st.ProcessInto(b1, false, b4); !errors.Is(err, ErrDimensionMismatch) {
		t.Fatal("ProcessInto incompatible output should fail")
	}
	if _, err := lane.ValueAtTime(math.NaN()); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("ValueAtTime NaN should fail")
	}
	if _, err := AutomationLaneFromPoints(0.0, []AutomationPoint{{TimeSeconds: 0, Value: math.NaN()}}); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("AutomationLaneFromPoints NaN value should fail")
	}
	if err := lane.AddPoint(AutomationPoint{TimeSeconds: 0, Value: math.NaN()}); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("AddPoint NaN value should fail")
	}
	if v, err := interpolateSegment(1.0, 2.0, 1.0, CurveStep); err != nil || v != 2.0 {
		t.Fatalf("interpolateSegment Step u=1 got %g, %v", v, err)
	}
	if v, err := interpolateSegment(1.0, 2.0, 0.0, CurveLinear); err != nil || v != 1.0 {
		t.Fatalf("interpolateSegment Linear u=0 got %g, %v", v, err)
	}
	if _, err := mix.AddStrip(nil); !errors.Is(err, ErrInvalidRouting) {
		t.Fatal("AddStrip(nil) should fail")
	}
	if err := mix.SetStripGainLinear(0, math.NaN()); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("SetStripGainLinear NaN should fail")
	}
	if err := mix.SetStripGainDB(0, math.NaN()); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("SetStripGainDB NaN should fail")
	}
	if err := mix.SetStripPan(0, math.NaN()); !errors.Is(err, ErrNonFiniteInput) {
		t.Fatal("SetStripPan NaN should fail")
	}
	// Bus pre-fader and post-fader send overflow
	mBusOvPre, _ := NewStudioMixer(1, 2, 48000.0, 2)
	_ = mBusOvPre.AddBusSend(1, AuxSend{BusIndex: 0, LevelLinear: MaxGainLinear, PreFader: true})
	stB1, _ := NewChannelStrip(1)
	_, _ = mBusOvPre.AddStrip(stB1)
	if _, err := mBusOvPre.ProcessWithBusOutputs([]*AudioBlock{inMax1}); !errors.Is(err, ErrNonFiniteOutput) {
		t.Fatal("bus pre-fader send overflow should fail")
	}
	mBusOvPost, _ := NewStudioMixer(1, 2, 48000.0, 2)
	_ = mBusOvPost.AddBusSend(1, AuxSend{BusIndex: 0, LevelLinear: MaxGainLinear, PreFader: false})
	_, _ = mBusOvPost.AddStrip(stB1)
	if _, err := mBusOvPost.ProcessWithBusOutputs([]*AudioBlock{inMax1}); !errors.Is(err, ErrNonFiniteOutput) {
		t.Fatal("bus post-fader send overflow should fail")
	}
}

func TestZeroValueStructRejection(t *testing.T) {
	t.Parallel()

	t.Run("AudioBlock_ZeroAndPartial", func(t *testing.T) {
		t.Parallel()
		zero := &AudioBlock{}
		valid, err := NewAudioBlock(2, 4, 48000.0)
		if err != nil {
			t.Fatal(err)
		}

		if err := zero.CheckCompatible(zero); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zero.CheckCompatible(zero) = %v, want ErrZeroDimension", err)
		}
		if err := valid.CheckCompatible(zero); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("valid.CheckCompatible(zero) = %v, want ErrZeroDimension", err)
		}
		if err := zero.CheckCompatible(valid); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zero.CheckCompatible(valid) = %v, want ErrZeroDimension", err)
		}
		if err := zero.CopyFrom(zero); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zero.CopyFrom(zero) = %v, want ErrZeroDimension", err)
		}
		if err := valid.CopyFrom(zero); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("valid.CopyFrom(zero) = %v, want ErrZeroDimension", err)
		}
		if err := zero.AccumulateFrom(zero, 1.0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zero.AccumulateFrom(zero) = %v, want ErrZeroDimension", err)
		}
		if err := valid.AccumulateFrom(zero, 1.0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("valid.AccumulateFrom(zero) = %v, want ErrZeroDimension", err)
		}
		if err := zero.Sanitize(); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zero.Sanitize() = %v, want ErrZeroDimension", err)
		}
		if _, err := zero.Channel(0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zero.Channel(0) = %v, want ErrZeroDimension", err)
		}
		if _, err := zero.ChannelMut(0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zero.ChannelMut(0) = %v, want ErrZeroDimension", err)
		}
		if err := zero.ToInterleavedF64(nil); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zero.ToInterleavedF64 = %v, want ErrZeroDimension", err)
		}
		if err := zero.ToInterleavedF32(nil); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zero.ToInterleavedF32 = %v, want ErrZeroDimension", err)
		}
		if err := zero.ToInterleavedF32Finite(nil); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zero.ToInterleavedF32Finite = %v, want ErrZeroDimension", err)
		}
		if err := zero.ToInterleavedI16(nil); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zero.ToInterleavedI16 = %v, want ErrZeroDimension", err)
		}
		if _, err := MeasureBlock(zero); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("MeasureBlock(zero) = %v, want ErrZeroDimension", err)
		}
		if _, err := (MeterDetector{}).MeasureBlock(zero); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("MeterDetector.MeasureBlock(zero) = %v, want ErrZeroDimension", err)
		}

		noRate := &AudioBlock{channels: 2, frames: 2}
		if err := noRate.Sanitize(); !errors.Is(err, ErrZeroDivision) {
			t.Fatalf("noRate.Sanitize() = %v, want ErrZeroDivision", err)
		}
		noSamples := &AudioBlock{channels: 2, frames: 2, sampleRateHz: 48000.0}
		if err := noSamples.Sanitize(); !errors.Is(err, ErrDimensionMismatch) {
			t.Fatalf("noSamples.Sanitize() = %v, want ErrDimensionMismatch", err)
		}
	})

	t.Run("ChannelStrip_ZeroValue", func(t *testing.T) {
		t.Parallel()
		zeroStrip := &ChannelStrip{}
		zeroBlk := &AudioBlock{}
		valid, _ := NewAudioBlock(2, 4, 48000.0)
		out := valid.Clone()

		if err := zeroStrip.ProcessInto(zeroBlk, false, zeroBlk); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroStrip.ProcessInto(zero, zero) = %v, want ErrZeroDimension", err)
		}
		if err := zeroStrip.ProcessInto(valid, false, out); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroStrip.ProcessInto(valid, out) = %v, want ErrZeroDimension", err)
		}
		if err := zeroStrip.SetGainLinear(1.0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroStrip.SetGainLinear = %v, want ErrZeroDimension", err)
		}
		if err := zeroStrip.SetGainDB(0.0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroStrip.SetGainDB = %v, want ErrZeroDimension", err)
		}
		if err := zeroStrip.SetPan(0.0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroStrip.SetPan = %v, want ErrZeroDimension", err)
		}
		if err := zeroStrip.SetTargetBus(0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroStrip.SetTargetBus = %v, want ErrZeroDimension", err)
		}
		if err := zeroStrip.AddSend(AuxSend{BusIndex: 0, LevelLinear: 0.5}); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroStrip.AddSend = %v, want ErrZeroDimension", err)
		}
		zeroStrip.SetMute(true)
		zeroStrip.SetSolo(true)
		zeroStrip.SetPolarityInvert(true)
		if zeroStrip.IsMuted() || zeroStrip.IsSoloed() || zeroStrip.IsPolarityInverted() || zeroStrip.IsAudible(false) {
			t.Fatal("uninitialized ChannelStrip should remain immutable and inaudible")
		}
		if cp := zeroStrip.Clone(); cp == nil || cp.initialized {
			t.Fatal("zeroStrip.Clone should stay uninitialized")
		}
	})

	t.Run("SafetyLimiter_ZeroValue", func(t *testing.T) {
		t.Parallel()
		zeroLim := &SafetyLimiter{}
		zeroBlk := &AudioBlock{}
		validBlk, _ := NewAudioBlock(2, 4, 48000.0)
		validLim, _ := NewSafetyLimiter(2, 48000.0, DefaultSafetyLimiterConfig())

		if _, err := zeroLim.ProcessBlock(zeroBlk); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroLim.ProcessBlock(zeroBlk) = %v, want ErrZeroDimension", err)
		}
		if _, err := zeroLim.ProcessBlock(validBlk); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroLim.ProcessBlock(validBlk) = %v, want ErrZeroDimension", err)
		}
		if _, err := validLim.ProcessBlock(zeroBlk); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("validLim.ProcessBlock(zeroBlk) = %v, want ErrZeroDimension", err)
		}
		zeroLim.Reset()
		if zeroLim.gainEnvelope != 0.0 {
			t.Fatal("zeroLim.Reset should be a no-op on uninitialized SafetyLimiter")
		}
	})

	t.Run("StudioMixer_ZeroValue", func(t *testing.T) {
		t.Parallel()
		zeroMix := &StudioMixer{}
		validStrip, _ := NewChannelStrip(0)
		zeroStrip := &ChannelStrip{}
		zeroBlk := &AudioBlock{}

		if _, err := zeroMix.AddStrip(validStrip); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroMix.AddStrip(validStrip) = %v, want ErrZeroDimension", err)
		}
		if _, err := zeroMix.Strip(0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroMix.Strip(0) = %v, want ErrZeroDimension", err)
		}
		if err := zeroMix.SetStripGainLinear(0, 1.0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroMix.SetStripGainLinear = %v, want ErrZeroDimension", err)
		}
		if err := zeroMix.SetBusGainLinear(0, 1.0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroMix.SetBusGainLinear = %v, want ErrZeroDimension", err)
		}
		if err := zeroMix.AddBusSend(0, AuxSend{BusIndex: 0, LevelLinear: 0.5}); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroMix.AddBusSend = %v, want ErrZeroDimension", err)
		}
		if err := zeroMix.Process(nil, zeroBlk); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroMix.Process = %v, want ErrZeroDimension", err)
		}
		if _, err := zeroMix.ProcessWithBusOutputs(nil); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("zeroMix.ProcessWithBusOutputs = %v, want ErrZeroDimension", err)
		}

		validMix, _ := NewStudioMixer(2, 4, 48000.0, 2)
		if _, err := validMix.AddStrip(zeroStrip); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("validMix.AddStrip(zeroStrip) = %v, want ErrZeroDimension", err)
		}
		if _, err := validMix.AddStrip(validStrip); err != nil {
			t.Fatal(err)
		}
		if err := validMix.Process([]*AudioBlock{zeroBlk}, zeroBlk); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("validMix.Process(zeroOut) = %v, want ErrZeroDimension", err)
		}
		validOut, _ := NewAudioBlock(2, 4, 48000.0)
		if err := validMix.Process([]*AudioBlock{zeroBlk}, validOut); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("validMix.Process(zeroIn) = %v, want ErrZeroDimension", err)
		}
	})
}

func TestNilReceiversNoPanic(t *testing.T) {
	t.Parallel()

	t.Run("AudioBlock_Nil", func(t *testing.T) {
		t.Parallel()
		var nb *AudioBlock
		valid, _ := NewAudioBlock(2, 4, 48000.0)
		if nb.Channels() != 0 || nb.Frames() != 0 || nb.SampleRateHz() != 0.0 || nb.SampleCount() != 0 || nb.Samples() != nil {
			t.Fatal("nil AudioBlock getters returned unexpected non-zero values")
		}
		nb.Clear()
		if nb.Clone() != nil || !nb.Equal(nil) || nb.Equal(valid) {
			t.Fatal("nil AudioBlock Clone/Equal mismatch")
		}
		if err := nb.Sanitize(); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("nb.Sanitize() = %v, want ErrZeroDimension", err)
		}
		if _, err := nb.Channel(0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("nb.Channel(0) = %v, want ErrZeroDimension", err)
		}
		if _, err := nb.ChannelMut(0); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("nb.ChannelMut(0) = %v, want ErrZeroDimension", err)
		}
		if err := nb.CheckCompatible(valid); !errors.Is(err, ErrDimensionMismatch) {
			t.Fatalf("nb.CheckCompatible = %v, want ErrDimensionMismatch", err)
		}
		if err := nb.CopyFrom(valid); !errors.Is(err, ErrDimensionMismatch) {
			t.Fatalf("nb.CopyFrom = %v, want ErrDimensionMismatch", err)
		}
		if err := nb.AccumulateFrom(valid, 1.0); !errors.Is(err, ErrDimensionMismatch) {
			t.Fatalf("nb.AccumulateFrom = %v, want ErrDimensionMismatch", err)
		}
	})

	t.Run("ChannelStrip_Nil", func(t *testing.T) {
		t.Parallel()
		var ns *ChannelStrip
		if ns.Clone() != nil || ns.GainLinear() != 0.0 || ns.IsMuted() || ns.IsSoloed() || ns.IsPolarityInverted() || ns.Pan() != 0.0 || ns.TargetBus() != 0 || ns.Sends() != nil || ns.IsAudible(false) {
			t.Fatal("nil ChannelStrip getters returned unexpected non-zero values")
		}
		ns.SetMute(true)
		ns.SetSolo(true)
		ns.SetPolarityInvert(true)
		if err := ns.SetPan(0.0); !errors.Is(err, ErrInvalidRouting) {
			t.Fatalf("ns.SetPan = %v, want ErrInvalidRouting", err)
		}
	})

	t.Run("SafetyLimiter_Nil", func(t *testing.T) {
		t.Parallel()
		var nl *SafetyLimiter
		valid, _ := NewAudioBlock(2, 4, 48000.0)
		if nl.Clone() != nil || nl.Channels() != 0 || nl.SampleRateHz() != 0.0 || nl.CeilingLinear() != 0.0 || nl.LookaheadFrames() != 0 {
			t.Fatal("nil SafetyLimiter getters returned unexpected non-zero values")
		}
		nl.Reset()
		if _, err := nl.ProcessBlock(valid); !errors.Is(err, ErrZeroDimension) {
			t.Fatalf("nl.ProcessBlock = %v, want ErrZeroDimension", err)
		}
	})

	t.Run("StudioMixer_Nil", func(t *testing.T) {
		t.Parallel()
		var nm *StudioMixer
		if nm.Channels() != 0 || nm.Frames() != 0 || nm.SampleRateHz() != 0.0 || nm.Buses() != nil || nm.Strips() != nil || nm.TopoOrder() != nil || nm.TotalSends() != 0 {
			t.Fatal("nil StudioMixer getters returned unexpected non-zero values")
		}
		if _, err := nm.ProcessWithBusOutputs(nil); !errors.Is(err, ErrInvalidRouting) {
			t.Fatalf("nm.ProcessWithBusOutputs = %v, want ErrInvalidRouting", err)
		}
	})
}

func TestNegativeSubnormalsRejectedBeforeFTZ(t *testing.T) {
	t.Parallel()

	t.Run("ValidateGainLinear", func(t *testing.T) {
		t.Parallel()
		for _, bad := range []float64{-1e-31, -5e-324, -1e-40} {
			if _, err := ValidateGainLinear(bad); !errors.Is(err, ErrOutOfRange) {
				t.Fatalf("ValidateGainLinear(%g) = %v, want ErrOutOfRange", bad, err)
			}
			if _, err := LinearToDB(bad); !errors.Is(err, ErrOutOfRange) {
				t.Fatalf("LinearToDB(%g) = %v, want ErrOutOfRange", bad, err)
			}
			if _, err := NewAuxSend(0, bad, false); !errors.Is(err, ErrOutOfRange) {
				t.Fatalf("NewAuxSend(0, %g) = %v, want ErrOutOfRange", bad, err)
			}
		}

		st, _ := NewChannelStrip(0)
		if err := st.SetGainLinear(-5e-324); !errors.Is(err, ErrOutOfRange) {
			t.Fatalf("SetGainLinear(-5e-324) = %v, want ErrOutOfRange", err)
		}

		// -0.0 and positive subnormals canonicalize to +0.0 without error.
		negZero := math.Copysign(0.0, -1.0)
		for _, okVal := range []float64{negZero, 1e-31, 5e-324} {
			got, err := ValidateGainLinear(okVal)
			if err != nil {
				t.Fatalf("ValidateGainLinear(%g) unexpected error: %v", okVal, err)
			}
			assertHygienic(t, got, 0.0, 0.0)
		}
	})

	t.Run("NewSafetyLimiter_LookaheadSeconds", func(t *testing.T) {
		t.Parallel()
		for _, bad := range []float64{-5e-324, -1e-31, -1e-40} {
			cfg := SafetyLimiterConfig{
				CeilingLinear:    1.0,
				LookaheadSeconds: bad,
				ReleaseSeconds:   0.05,
			}
			if _, err := NewSafetyLimiter(2, 48000.0, cfg); !errors.Is(err, ErrOutOfRange) {
				t.Fatalf("NewSafetyLimiter(lookahead=%g) = %v, want ErrOutOfRange", bad, err)
			}
		}

		if _, err := NewSafetyLimiter(2, 48000.0, SafetyLimiterConfig{
			CeilingLinear:    1.0,
			LookaheadSeconds: math.NaN(),
			ReleaseSeconds:   0.05,
		}); !errors.Is(err, ErrNonFiniteInput) {
			t.Fatal("NewSafetyLimiter(lookahead=NaN) should fail with ErrNonFiniteInput")
		}

		// -0.0 and positive subnormals flush to 0 lookahead frames.
		for _, okVal := range []float64{math.Copysign(0.0, -1.0), 1e-31, 5e-324} {
			lim, err := NewSafetyLimiter(2, 48000.0, SafetyLimiterConfig{
				CeilingLinear:    1.0,
				LookaheadSeconds: okVal,
				ReleaseSeconds:   0.05,
			})
			if err != nil {
				t.Fatalf("NewSafetyLimiter(lookahead=%g) unexpected error: %v", okVal, err)
			}
			if lim.LookaheadFrames() != 0 {
				t.Fatalf("LookaheadFrames() = %d, want 0", lim.LookaheadFrames())
			}
		}
	})
}
