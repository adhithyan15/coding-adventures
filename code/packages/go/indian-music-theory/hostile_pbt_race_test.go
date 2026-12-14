package indianmusictheory

import (
	"errors"
	"fmt"
	"math"
	"strings"
	"testing"
)

type splitMix64 struct {
	state uint64
}

func (s *splitMix64) nextU64() uint64 {
	s.state += 0x9e3779b97f4a7c15
	z := s.state
	z = (z ^ (z >> 30)) * 0xbf58476d1ce4e5b9
	z = (z ^ (z >> 27)) * 0x94d049bb133111eb
	return z ^ (z >> 31)
}

func TestHostileShrutiTonicAndRatios(t *testing.T) {
	for idx := 22; idx <= 255; idx++ {
		if _, err := ShrutiRatio(uint8(idx)); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("ShrutiRatio(%d) should fail", idx)
		}
		if _, err := ShrutiInfoByIndex(uint8(idx)); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("ShrutiInfoByIndex(%d) should fail", idx)
		}
	}
	for _, badSa := range []float64{math.NaN(), math.Inf(1), math.Inf(-1), 0.0, -240.0, MinSaHz - 0.001, MaxSaHz + 0.001, 1e12} {
		if _, err := ValidateSaHz(badSa); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("ValidateSaHz(%v) should fail", badSa)
		}
		if _, err := ShrutiFrequencyHz(0, badSa, 0); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("ShrutiFrequencyHz(%v) should fail", badSa)
		}
	}
	if _, err := ShrutiFrequencyHz(0, 240.0, -9); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected octave -9 error")
	}
	if _, err := ShrutiFrequencyHz(0, 240.0, 9); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected octave 9 error")
	}
	for _, pair := range [][2]uint64{{0, 1}, {1, 0}, {0, 0}} {
		if _, err := NewRationalRatio(pair[0], pair[1]); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("NewRationalRatio(%d,%d) should fail", pair[0], pair[1])
		}
	}
	valid, _ := NewRationalRatio(3, 2)
	for _, bad := range []RationalRatio{{0, 0}, {1, 0}, {0, 1}} {
		if _, err := bad.CheckedMul(valid); err == nil {
			t.Fatal("bad.CheckedMul(valid) should fail")
		}
		if _, err := valid.CheckedMul(bad); err == nil {
			t.Fatal("valid.CheckedMul(bad) should fail")
		}
		if _, err := bad.CheckedDiv(valid); err == nil {
			t.Fatal("bad.CheckedDiv(valid) should fail")
		}
		if _, err := valid.CheckedDiv(bad); err == nil {
			t.Fatal("valid.CheckedDiv(bad) should fail")
		}
		if _, err := bad.NormalizeToOctave(); err == nil {
			t.Fatal("bad.NormalizeToOctave() should fail")
		}
		if _, err := bad.ToFrequencyHz(240.0, 0); err == nil {
			t.Fatal("bad.ToFrequencyHz() should fail")
		}
		if !math.IsNaN(bad.ToFloat64()) || !math.IsNaN(bad.ToCents()) {
			t.Fatal("bad ToFloat64/ToCents should be NaN")
		}
	}
	// Cmp coherence on unreduced literals
	unreduced := RationalRatio{2, 4}
	reduced := RationalRatio{1, 2}
	if unreduced == reduced || unreduced.Cmp(reduced) == 0 || unreduced.Cmp(reduced) != -reduced.Cmp(unreduced) {
		t.Fatal("Cmp/== coherence violated")
	}
	z1 := RationalRatio{0, 1}
	z2 := RationalRatio{0, 2}
	if z1.Cmp(z2) == 0 || z2.Cmp(z1) == 0 {
		t.Fatal("Cmp coherence violated for 0/1 vs 0/2")
	}
}

func TestHostileSCLParser(t *testing.T) {
	tooBig := strings.Repeat("!", MaxSCLBytes+1)
	if _, err := ParseSCL(tooBig); !errors.Is(err, ErrCapacityExceeded) {
		t.Fatal("expected MaxSCLBytes capacity exceeded")
	}
	tooManyDegrees := fmt.Sprintf("Too many\n%d\n", MaxSCLDegrees+1)
	if _, err := ParseSCL(tooManyDegrees); !errors.Is(err, ErrCapacityExceeded) {
		t.Fatal("expected MaxSCLDegrees capacity exceeded")
	}
	// Pathological comment flood within budget
	flood := strings.Repeat("! comment\n", 4000) + "Safe\n1\n2/1\n"
	if parsed, err := ParseSCL(flood); err != nil || len(parsed.Degrees) != 1 {
		t.Fatalf("comment flood failed: %v", err)
	}

	badDocs := []string{
		"",
		"! only comments\n! still comment\n",
		"Only description\n",
		"Bad count\n-1\n",
		"Bad count\n+3\n100.0\n200.0\n300.0\n",
		"Zero denom\n1\n3/0\n",
		"Zero num\n1\n0/3\n",
		"Zero int\n1\n0\n",
		"Unison ratio\n1\n1/1\n",
		"Unison int\n1\n1\n",
		"Sub-unison ratio\n1\n1/2\n",
		"Sub-unison extreme\n1\n1/18446744073709551615\n",
		"Double slash\n1\n3/2/1\n",
		"Mixed dot slash\n1\n1.5/2\n",
		"NaN cents\n1\nNaN.\n",
		"Inf cents\n1\ninf.\n",
		"Underscore cents\n1\n1_00.0\n",
		"Hex float cents\n1\n0x1.0p0\n",
		"Negative cents\n1\n-100.0\n",
		"Zero cents\n1\n0.0\n",
		fmt.Sprintf("Over max cents\n1\n%.1f\n", MaxSCLCents+1.0),
		"U64 overflow\n1\n18446744073709551616/1\n",
		"Too few lines\n2\n100.0\n",
		"Extra pitch lines\n1\n100.0\n200.0\n",
		"Empty pitch line\n1\n! inline only\n",
	}
	for _, doc := range badDocs {
		if _, err := ParseSCL(doc); err == nil {
			t.Fatalf("expected ParseSCL rejection for %q", doc)
		}
	}

	zeroDeg, err := ParseSCL("Empty scale\n0\n")
	if err != nil || zeroDeg.PeriodMultiplier() != 2.0 {
		t.Fatalf("0-degree scale failed: %v", err)
	}
	if _, err := zeroDeg.FrequencyForDegree(240.0, 0); err != nil {
		t.Fatalf("0-degree degree 0 failed: %v", err)
	}
	if _, err := zeroDeg.FrequencyForDegree(240.0, 1); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected 0-degree degree 1 error")
	}

	// Mutated ScalaScale degrees: underflow/NaN/zero rejected
	mutated, _ := ParseSCL("Valid\n1\n2/1\n")
	mutated.Degrees[0] = NewSclPitchRatio(RationalRatio{1, 4})
	if _, err := mutated.FrequencyForDegree(20.0, 512); err == nil {
		t.Fatal("expected underflow error")
	}
	mutated.Degrees[0] = NewSclPitchCents(math.NaN())
	if _, err := mutated.FrequencyForDegree(240.0, 1); err == nil {
		t.Fatal("expected NaN period error")
	}
	mutated.Degrees = []SclPitch{NewSclPitchCents(math.NaN()), NewSclPitchRatio(RationalRatio{2, 1})}
	if _, err := mutated.FrequencyForDegree(240.0, 1); err == nil {
		t.Fatal("expected NaN step multiplier error")
	}
}

func TestHostileOverflowRagaTalaOrnamentsMPE(t *testing.T) {
	huge, _ := NewRationalRatio(math.MaxUint64, 2)
	if _, err := huge.CheckedMul(huge); !errors.Is(err, ErrOverflow) {
		t.Fatal("expected rational mul overflow")
	}
	tiny, _ := NewRationalRatio(1, math.MaxUint64)
	if _, err := huge.CheckedDiv(tiny); !errors.Is(err, ErrOverflow) {
		t.Fatal("expected rational div overflow")
	}

	// Tihai bounds
	for _, bad := range [][3]uint64{
		{0, 4, 0},
		{MaxTalaBeats + 1, 4, 0},
		{16, 0, 0},
		{16, MaxTihaiBeats + 1, 0},
		{16, 4, MaxTihaiBeats + 1},
		{math.MaxUint64, math.MaxUint64, math.MaxUint64},
	} {
		if _, err := TihaiSolve(bad[0], bad[1], bad[2]); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected TihaiSolve(%v) rejection, got %v", bad, err)
		}
	}
	if _, err := FindTihaiCandidates(0, 2, 2, true); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected total_beats 0 rejection")
	}
	if _, err := FindTihaiCandidates(16, 0, 2, true); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected max_cycles 0 rejection")
	}
	if _, err := FindTihaiCandidates(16, 65, 2, true); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected max_cycles 65 rejection")
	}
	if _, err := FindTihaiCandidates(16, 2, 200, true); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected max_gap 200 rejection")
	}

	// Melakarta, Raga, Tala bounds
	if _, err := GetMelakartaInfo(0); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected MelakartaInfo(0) rejection")
	}
	if _, err := GetMelakartaInfo(73); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected MelakartaInfo(73) rejection")
	}
	if _, err := FindRagaByName(""); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected empty raga name rejection")
	}
	if _, err := FindRagaByName(strings.Repeat("a", 200)); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected oversized raga name rejection")
	}
	if _, err := FindRagaByName("NotARaga"); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected unknown raga rejection")
	}
	if _, err := (SwaraStep{Swara: SwaraSa, ShrutiIndex: 0, OctaveOffset: 10}).FrequencyHz(DefaultSaHz, math.MaxInt); !errors.Is(err, ErrOverflow) {
		t.Fatal("expected SwaraStep octave overflow")
	}

	teental := GetTala(TalaTeental)
	for _, badBPM := range []float64{math.NaN(), math.Inf(1), 0.0, -60.0, 9.9, 1000.1} {
		if _, err := teental.CycleDurationSeconds(badBPM, LayakariBarabar); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected BPM %v rejection", badBPM)
		}
	}

	// Ornament and MPE caps
	for _, badF := range []float64{math.NaN(), math.Inf(1), math.Inf(-1)} {
		if _, err := GenerateMeendCurve(badF, 0.0, 1.0, 8, MeendLinear); err == nil {
			t.Fatal("expected start NaN/Inf rejection")
		}
		if _, err := GenerateMeendCurve(0.0, badF, 1.0, 8, MeendLinear); err == nil {
			t.Fatal("expected end NaN/Inf rejection")
		}
		if _, err := GenerateMeendCurve(0.0, 100.0, badF, 8, MeendLinear); err == nil {
			t.Fatal("expected duration NaN/Inf rejection")
		}
		if _, err := GenerateGamakaCurve(0.0, badF, 5.0, 1.0, 8); err == nil {
			t.Fatal("expected gamaka depth NaN/Inf rejection")
		}
		if _, err := GenerateGamakaCurve(0.0, 50.0, badF, 1.0, 8); err == nil {
			t.Fatal("expected gamaka rate NaN/Inf rejection")
		}
		if _, err := GenerateAndolanCurve(0.0, badF, 2.0, 1.0, 8); err == nil {
			t.Fatal("expected andolan depth NaN/Inf rejection")
		}
		if _, err := GenerateAndolanCurve(0.0, 50.0, badF, 1.0, 8); err == nil {
			t.Fatal("expected andolan rate NaN/Inf rejection")
		}
		if _, err := GenerateKanSwarCurve(100.0, 0.0, badF, 1.0, 8); err == nil {
			t.Fatal("expected kan swar fraction NaN/Inf rejection")
		}
		if _, err := MpePitchBend14BitFloat64(badF, 48); err == nil {
			t.Fatal("expected MpePitchBend14BitFloat64 NaN/Inf rejection")
		}
	}
	if _, err := GenerateMeendCurve(0, 100, 1, 0, MeendLinear); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected sample_count 0 error")
	}
	if _, err := GenerateMeendCurve(0, 100, 1, MaxCurvePoints+1, MeendLinear); !errors.Is(err, ErrCapacityExceeded) {
		t.Fatal("expected MaxCurvePoints error")
	}
	if _, err := GenerateGamakaCurve(math.NaN(), 50, 5, 1, 8); err == nil {
		t.Fatal("expected gamaka center NaN error")
	}
	if _, err := GenerateAndolanCurve(math.NaN(), 50, 5, 1, 8); err == nil {
		t.Fatal("expected andolan center NaN error")
	}
	if _, err := GenerateKanSwarCurve(math.NaN(), 0, 0.2, 1, 8); err == nil {
		t.Fatal("expected kan grace NaN error")
	}
	if _, err := GenerateKanSwarCurve(0, math.NaN(), 0.2, 1, 8); err == nil {
		t.Fatal("expected kan main NaN error")
	}

	// MPE validation & bounds
	if _, err := MpePitchBend14BitFloat64(0, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected range 0 err")
	}
	if _, err := MpePitchBend14BitFloat64(5000, 48); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected out-of-range cents err")
	}
	if _, err := ConfigureLowerZone(0, 48); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected 0 member channels err")
	}
	if _, err := ConfigureLowerZone(1, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected 0 bend range err")
	}
	pt := CurvePoint{TimeSeconds: 0, PitchCents: 0, TimbreCC74: 64, Pressure: 64}
	if _, err := ExportOrnamentNote(0, 60, 100, []CurvePoint{pt}, 48); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected member_channel 0 err")
	}
	if _, err := ExportOrnamentNote(1, 128, 100, []CurvePoint{pt}, 48); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected note 128 err")
	}
	if _, err := ExportOrnamentNote(1, 60, 128, []CurvePoint{pt}, 48); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected velocity 128 err")
	}
	if _, err := ExportOrnamentNote(1, 60, 100, nil, 48); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected empty curve err")
	}
	tooManyPts := make([]CurvePoint, MaxCurvePoints)
	if _, err := ExportOrnamentNote(1, 60, 100, tooManyPts, 48); !errors.Is(err, ErrCapacityExceeded) {
		t.Fatal("expected MaxMPEEvents err")
	}
	if _, err := ExportOrnamentNote(1, 60, 100, []CurvePoint{{PitchCents: 0, TimbreCC74: 128, Pressure: 64}}, 48); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected invalid cc74 err")
	}
	if _, err := ExportOrnamentNote(1, 60, 100, []CurvePoint{{PitchCents: 0, TimbreCC74: 64, Pressure: 128}}, 48); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected invalid pressure err")
	}
	if _, err := ExportOrnamentNote(1, 60, 100, []CurvePoint{{PitchCents: 0}}, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected invalid bend range err")
	}

	oversizedEvs := make([]MpeEvent, MaxMPEEvents+1)
	if _, err := EncodeMIDIMessages(oversizedEvs); !errors.Is(err, ErrCapacityExceeded) {
		t.Fatal("expected EncodeMIDIMessages MaxMPEEvents err")
	}
	// EncodeMIDIMessages individual event error paths
	badEvents := []MpeEvent{
		NewMpeConfigEvent(1, 4),
		NewMpeConfigEvent(0, 16),
		NewMpeRpnBendRangeEvent(16, 48, 0),
		NewMpeRpnBendRangeEvent(1, 128, 0),
		NewMpeRpnBendRangeEvent(1, 48, 128),
		NewMpeNoteOnEvent(16, 60, 100),
		NewMpeNoteOnEvent(1, 128, 100),
		NewMpeNoteOnEvent(1, 60, 128),
		NewMpeNoteOffEvent(16, 60, 0),
		NewMpeNoteOffEvent(1, 128, 0),
		NewMpeNoteOffEvent(1, 60, 128),
		NewMpePitchBendEvent(16, 8192),
		NewMpePitchBendEvent(1, MIDIPitchBendMax+1),
		NewMpeSlideCC74Event(16, 64),
		NewMpeSlideCC74Event(1, 128),
		NewMpeChannelPressureEvent(16, 64),
		NewMpeChannelPressureEvent(1, 128),
		{Kind: MpeEventKind(99)},
	}
	for _, bev := range badEvents {
		if _, err := EncodeMIDIMessages([]MpeEvent{bev}); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected invalid input for %+v", bev)
		}
	}

	// O(1) bounded error messages on multibyte UTF-8
	longUTF8 := strings.Repeat("स", 300)
	err := NewInvalidInputError(longUTF8)
	var mte *MusicTheoryError
	if !errors.As(err, &mte) || len(mte.Message) > MaxErrorMessageBytes || !strings.HasSuffix(mte.Message, "...") {
		t.Fatalf("expected bounded UTF-8 error message, got len=%d", len(mte.Message))
	}
}

func TestPBTSplitMix64(t *testing.T) {
	rng := splitMix64{state: 0x1D01_2254_5241_5449}
	for range 500 {
		a := 1 + (rng.nextU64() % 10_000)
		b := 1 + (rng.nextU64() % 10_000)
		c := 1 + (rng.nextU64() % 10_000)
		d := 1 + (rng.nextU64() % 10_000)
		r1, err := NewRationalRatio(a, b)
		if err != nil {
			t.Fatal(err)
		}
		r2, err := NewRationalRatio(c, d)
		if err != nil {
			t.Fatal(err)
		}
		prod, err := r1.CheckedMul(r2)
		if err != nil {
			t.Fatal(err)
		}
		back, err := prod.CheckedDiv(r2)
		if err != nil || back != r1 {
			t.Fatalf("mul/div roundtrip failed: %v != %v (%v)", back, r1, err)
		}
		folded, err := prod.NormalizeToOctave()
		if err != nil || folded.Num < folded.Den || folded.Num >= 2*folded.Den {
			t.Fatalf("octave fold invariant failed: %v (%v)", folded, err)
		}
	}

	rng = splitMix64{state: 0x1D01_5449_4841_4953}
	for range 500 {
		total := 1 + (rng.nextU64() % 100)
		phrase := 1 + (rng.nextU64() % 200)
		gap := rng.nextU64() % 50
		plan, err := TihaiSolve(total, phrase, gap)
		if err != nil || plan.TotalSpan != 3*phrase+2*gap || plan.CyclesSpanned < 1 || plan.StartBeat >= total || (plan.StartBeat+plan.TotalSpan)%total != 0 {
			t.Fatalf("tihai PBT failed: %+v (%v)", plan, err)
		}
	}

	// MPE pitch bend monotonicity & MIDI framing
	rng = splitMix64{state: 0x1D01_4D50_4542_454E}
	for range 300 {
		br := 1 + uint8(rng.nextU64()%96)
		maxC := int64(br) * 100
		c1 := -maxC + int64(rng.nextU64()%uint64(2*maxC+1))
		c2 := -maxC + int64(rng.nextU64()%uint64(2*maxC+1))
		b1, err := MpePitchBend14Bit(c1, br)
		if err != nil {
			t.Fatal(err)
		}
		b2, err := MpePitchBend14Bit(c2, br)
		if err != nil {
			t.Fatal(err)
		}
		if (c1 <= c2 && b1 > b2) || (c1 > c2 && b1 < b2) {
			t.Fatalf("monotonicity failed: (%d -> %d) vs (%d -> %d)", c1, b1, c2, b2)
		}
	}

	for range 50 {
		start := float64(int64(rng.nextU64()%2400) - 1200)
		end := float64(int64(rng.nextU64()%2400) - 1200)
		pts := 4 + int(rng.nextU64()%64)
		c1, _ := GenerateMeendCurve(start, end, 0.5, pts, MeendSmoothCosine)
		c2, _ := GenerateGamakaCurve(0.0, 100.0, 6.0, 0.5, pts)
		c3, _ := GenerateAndolanCurve(0.0, 40.0, 2.0, 0.5, pts)
		for _, c := range [][]CurvePoint{c1, c2, c3} {
			evs, err := ExportOrnamentNote(1+uint8(rng.nextU64()%15), 60, 100, c, DefaultMPEBendRangeSemitones)
			if err != nil {
				t.Fatal(err)
			}
			raw, err := EncodeMIDIMessages(evs)
			if err != nil || len(raw) == 0 {
				t.Fatalf("EncodeMIDIMessages failed: %v", err)
			}
			for i := 0; i < len(raw); {
				status := raw[i]
				if status < 0x80 {
					t.Fatalf("expected status byte at %d, got 0x%02X", i, status)
				}
				dlen := 2
				if (status & 0xF0) == 0xD0 {
					dlen = 1
				}
				for d := 1; d <= dlen; d++ {
					if raw[i+d] >= 0x80 {
						t.Fatalf("expected data byte at %d, got 0x%02X", i+d, raw[i+d])
					}
				}
				i += 1 + dlen
			}
		}
	}

	// SCL fuzz never panics
	rng = splitMix64{state: 0x1D01_5343_4C46_555A}
	alphabet := "0123456789/.\n! +-abcdefghijklmnopqrstuvwxyzINFTYnan\r\t"
	for range 300 {
		l := int(rng.nextU64() % 256)
		var sb strings.Builder
		sb.Grow(l)
		for range l {
			sb.WriteByte(alphabet[int(rng.nextU64()%uint64(len(alphabet)))])
		}
		_, _ = ParseSCL(sb.String())
	}
}

func TestConcurrentRaceSafety(t *testing.T) {
	sclText := Export22ShrutiSCL()
	t.Run("workers", func(t *testing.T) {
		for g := range 8 {
			id := g
			t.Run(fmt.Sprintf("worker_%d", id), func(t *testing.T) {
				t.Parallel()
				for iter := range 40 {
					scale, err := ParseSCL(sclText)
					if err != nil || len(scale.Degrees) != 22 {
						t.Fatalf("worker %d ParseSCL: %v", id, err)
					}
					if _, err := scale.FrequencyForDegree(DefaultSaHz, iter%22); err != nil {
						t.Fatalf("worker %d FrequencyForDegree: %v", id, err)
					}
					raga, err := FindRagaByName("Yaman")
					if err != nil {
						t.Fatalf("worker %d FindRagaByName: %v", id, err)
					}
					// Mutate returned slice locally to ensure no shared slice race exists.
					raga.Aroha[0].OctaveOffset = 1
					if _, err := GetRaga(RagaYaman).ArohaFrequenciesHz(DefaultSaHz); err != nil {
						t.Fatalf("worker %d ArohaFrequenciesHz: %v", id, err)
					}
					tala := GetTala(TalaTeental)
					tala.Divisions[0].Beats = 99
					if len(GetTala(TalaTeental).BeatMarkers()) != 16 {
						t.Fatalf("worker %d Tala shared state corrupted", id)
					}
					if _, err := TihaiSolve(16, uint64(1+(iter%10)), 1); err != nil {
						t.Fatalf("worker %d TihaiSolve: %v", id, err)
					}
					curve, err := GenerateMeendCurve(0, 200, 0.25, 8, MeendSmoothCosine)
					if err != nil {
						t.Fatalf("worker %d GenerateMeendCurve: %v", id, err)
					}
					evs, err := ExportOrnamentNote(uint8(1+(id%15)), 60, 100, curve, DefaultMPEBendRangeSemitones)
					if err != nil {
						t.Fatalf("worker %d ExportOrnamentNote: %v", id, err)
					}
					if _, err := EncodeMIDIMessages(evs); err != nil {
						t.Fatalf("worker %d EncodeMIDIMessages: %v", id, err)
					}
				}
			})
		}
	})
}

func TestRound1AuditRegressions(t *testing.T) {
	// 1. Tala BeatMarkers capacity cap and CycleDurationSeconds zero TotalBeats error kind.
	hostileDivs := make([]TalaDivision, 10_000)
	for i := range hostileDivs {
		hostileDivs[i] = TalaDivision{Beats: 255, StartMarker: BeatMarker{Kind: MarkerBeat}}
	}
	hostileTala := Tala{Name: "Hostile", TotalBeats: 16, Divisions: hostileDivs}
	if markers := hostileTala.BeatMarkers(); markers != nil {
		t.Fatalf("expected nil markers for oversized Tala divisions, got len=%d", len(markers))
	}
	if _, err := hostileTala.BeatMarkersChecked(); !errors.Is(err, ErrCapacityExceeded) {
		t.Fatalf("expected ErrCapacityExceeded from BeatMarkersChecked, got %v", err)
	}
	tooManyDivs := Tala{Name: "TooManyDivs", Divisions: make([]TalaDivision, MaxTalaBeats+1)}
	if _, err := tooManyDivs.BeatMarkersChecked(); !errors.Is(err, ErrCapacityExceeded) {
		t.Fatalf("expected ErrCapacityExceeded for >MaxTalaBeats divisions, got %v", err)
	}
	if markers := tooManyDivs.BeatMarkers(); markers != nil {
		t.Fatalf("expected nil markers for >MaxTalaBeats divisions, got len=%d", len(markers))
	}
	if markers, err := GetTala(TalaTeental).BeatMarkersChecked(); err != nil || len(markers) != 16 {
		t.Fatalf("expected 16 markers for Teental, got len=%d err=%v", len(markers), err)
	}
	if _, err := (Tala{TotalBeats: 0}).CycleDurationSeconds(120.0, LayakariBarabar); !errors.Is(err, ErrInvalidInput) {
		t.Fatalf("expected ErrInvalidInput for zero TotalBeats, got %v", err)
	}

	// 2. Typed-nil and zero-value MusicTheoryError guards.
	var nilMTE *MusicTheoryError
	if got := nilMTE.Error(); got == "" {
		t.Fatal("expected non-empty string from (*MusicTheoryError)(nil).Error()")
	}
	if nilMTE.Is(ErrInvalidInput) {
		t.Fatal("expected (*MusicTheoryError)(nil).Is(ErrInvalidInput) == false")
	}
	if ErrInvalidInput.Is(nilMTE) {
		t.Fatal("expected ErrInvalidInput.Is((*MusicTheoryError)(nil)) == false")
	}
	if ErrInvalidInput.Is(nil) {
		t.Fatal("expected ErrInvalidInput.Is(nil) == false")
	}
	if got := (&MusicTheoryError{}).Error(); got == "" {
		t.Fatal("expected non-empty string from zero-value MusicTheoryError")
	}

	// 3. ParseSCL embedded NUL/control bytes and subnormal cents rejection.
	if _, err := ParseSCL("Evil\x00Hidden\x1b[31m\n1\n2/1\n"); !errors.Is(err, ErrMalformedScale) {
		t.Fatalf("expected ErrMalformedScale for NUL/ESC in description, got %v", err)
	}
	for _, b := range []byte{0x00, 0x01, 0x08, 0x0E, 0x1B, 0x1F, 0x7F} {
		doc := fmt.Sprintf("Desc\n1\n100.0 %c\n", b)
		if _, err := ParseSCL(doc); !errors.Is(err, ErrMalformedScale) {
			t.Fatalf("expected ErrMalformedScale for control byte 0x%02X, got %v", b, err)
		}
	}
	for _, doc := range []string{
		"Subnormal\n1\n5.e-324\n",
		"Subnormal\n1\n1.e-31\n",
	} {
		if _, err := ParseSCL(doc); !errors.Is(err, ErrMalformedScale) {
			t.Fatalf("expected ErrMalformedScale for subnormal cents %q, got %v", doc, err)
		}
	}
	if parsed, err := ParseSCL("ValidTiny\n1\n1.e-30\n"); err != nil || len(parsed.Degrees) != 1 {
		t.Fatalf("expected 1e-30 cents to parse, got %v", err)
	}

	// 4. Ornament subnormal duration rejection and -0.0 / <1e-30 canonicalization.
	negZero := math.Copysign(0.0, -1.0)
	kan, err := GenerateKanSwarCurve(100.0, negZero, 0.2, 1.0, 4)
	if err != nil {
		t.Fatalf("GenerateKanSwarCurve failed: %v", err)
	}
	if kan[3].PitchCents != 0.0 || math.Signbit(kan[3].PitchCents) {
		t.Fatalf("expected +0.0 PitchCents on KanSwar final point, got %g (signbit=%v)", kan[3].PitchCents, math.Signbit(kan[3].PitchCents))
	}
	if kan[0].TimeSeconds != 0.0 || math.Signbit(kan[0].TimeSeconds) {
		t.Fatalf("expected +0.0 TimeSeconds on KanSwar initial point, got %g", kan[0].TimeSeconds)
	}
	meendNegZero, err := GenerateMeendCurve(negZero, negZero, 1.0, 4, MeendLinear)
	if err != nil {
		t.Fatalf("GenerateMeendCurve failed: %v", err)
	}
	for i, pt := range meendNegZero {
		if math.Signbit(pt.PitchCents) || math.Signbit(pt.TimeSeconds) {
			t.Fatalf("point %d has negative zero: %+v", i, pt)
		}
	}
	if meendTiny, err := GenerateMeendCurve(1e-31, 1e-31, 1e-30, 4, MeendLinear); err != nil {
		t.Fatalf("GenerateMeendCurve tiny failed: %v", err)
	} else {
		for i, pt := range meendTiny {
			if pt.PitchCents != 0.0 || math.Signbit(pt.PitchCents) {
				t.Fatalf("point %d expected FTZ +0.0 PitchCents, got %g", i, pt.PitchCents)
			}
			if i == 1 && (pt.TimeSeconds != 0.0 || math.Signbit(pt.TimeSeconds)) {
				t.Fatalf("point 1 expected FTZ +0.0 TimeSeconds, got %g", pt.TimeSeconds)
			}
		}
	}
	if gam, err := GenerateGamakaCurve(negZero, 0.0, 0.0, 1.0, 4); err != nil || math.Signbit(gam[0].PitchCents) {
		t.Fatalf("GenerateGamakaCurve -0.0 canonicalization failed: err=%v pt=%+v", err, gam)
	}
	if ando, err := GenerateAndolanCurve(negZero, 0.0, 0.0, 1.0, 4); err != nil || math.Signbit(ando[0].PitchCents) {
		t.Fatalf("GenerateAndolanCurve -0.0 canonicalization failed: err=%v pt=%+v", err, ando)
	}
	for _, badDur := range []float64{5e-324, 1e-31, negZero} {
		if _, err := GenerateMeendCurve(0, 100, badDur, 4, MeendLinear); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected ErrInvalidInput for Meend duration=%g, got %v", badDur, err)
		}
		if _, err := GenerateGamakaCurve(0, 50, 5, badDur, 4); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected ErrInvalidInput for Gamaka duration=%g, got %v", badDur, err)
		}
		if _, err := GenerateAndolanCurve(0, 20, 2, badDur, 4); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected ErrInvalidInput for Andolan duration=%g, got %v", badDur, err)
		}
		if _, err := GenerateKanSwarCurve(100, 0, 0.2, badDur, 4); !errors.Is(err, ErrInvalidInput) {
			t.Fatalf("expected ErrInvalidInput for KanSwar duration=%g, got %v", badDur, err)
		}
	}
}
