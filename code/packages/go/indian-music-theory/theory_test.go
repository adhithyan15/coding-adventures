package indianmusictheory

import (
	"errors"
	"math"
	"strings"
	"testing"
)

func TestErrorKindsAndFormatting(t *testing.T) {
	cases := []struct {
		err  error
		want error
		kind ErrorKind
		text string
	}{
		{NewInvalidInputError("bad"), ErrInvalidInput, ErrKindInvalidInput, "INVALID_INPUT"},
		{NewOverflowError("ovf"), ErrOverflow, ErrKindOverflow, "OVERFLOW"},
		{NewMalformedScaleError("scl"), ErrMalformedScale, ErrKindMalformedScale, "MALFORMED_SCALE"},
		{NewCapacityExceededError("cap"), ErrCapacityExceeded, ErrKindCapacityExceeded, "CAPACITY_EXCEEDED"},
	}
	for _, tc := range cases {
		if !errors.Is(tc.err, tc.want) {
			t.Fatalf("errors.Is(%v, %v) = false", tc.err, tc.want)
		}
		if errors.Is(tc.err, errors.New("other")) {
			t.Fatal("matched unrelated error")
		}
		if tc.kind.String() != tc.text || tc.err.Error() == "" {
			t.Fatalf("unexpected kind/error string: %q %q", tc.kind.String(), tc.err.Error())
		}
	}
	if ErrorKind(99).String() != "UNKNOWN_ERROR" {
		t.Fatal("expected UNKNOWN_ERROR")
	}
	if (&MusicTheoryError{Kind: ErrorKind(99)}).Error() != "unknown music theory error" {
		t.Fatal("expected unknown error message")
	}
}

func TestShrutiAndRationalUnit(t *testing.T) {
	table := ShrutiTable()
	for idx, info := range table {
		if int(info.Index) != idx {
			t.Fatalf("index mismatch: %d != %d", info.Index, idx)
		}
		if GcdU64(info.Ratio.Num, info.Ratio.Den) != 1 {
			t.Fatalf("unreduced ratio at %d: %s", idx, info.Ratio)
		}
		if info.Ratio.Num < info.Ratio.Den || info.Ratio.Num >= 2*info.Ratio.Den {
			t.Fatalf("out of octave at %d: %s", idx, info.Ratio)
		}
		if idx > 0 && table[idx-1].Ratio.Cmp(info.Ratio) >= 0 {
			t.Fatalf("table not ascending at %d", idx)
		}
		gotInfo, err := ShrutiInfoByIndex(uint8(idx))
		if err != nil || gotInfo != info {
			t.Fatalf("ShrutiInfoByIndex(%d) = %+v, %v", idx, gotInfo, err)
		}
	}

	g, err := NewRationalRatio(5, 4)
	if err != nil {
		t.Fatal(err)
	}
	p, err := NewRationalRatio(3, 2)
	if err != nil {
		t.Fatal(err)
	}
	n, err := g.CheckedMul(p)
	if err != nil || n != (RationalRatio{15, 8}) || n.String() != "15/8" {
		t.Fatalf("5/4 * 3/2 = %v (%v)", n, err)
	}
	octaveUp, err := (RationalRatio{9, 4}).NormalizeToOctave()
	if err != nil || octaveUp != (RationalRatio{9, 8}) {
		t.Fatalf("normalize 9/4 = %v (%v)", octaveUp, err)
	}
	octaveDown, err := (RationalRatio{3, 4}).NormalizeToOctave()
	if err != nil || octaveDown != (RationalRatio{3, 2}) {
		t.Fatalf("normalize 3/4 = %v (%v)", octaveDown, err)
	}
	div, err := p.CheckedDiv(g)
	if err != nil || div != (RationalRatio{6, 5}) {
		t.Fatalf("3/2 / 5/4 = %v (%v)", div, err)
	}
	if math.Abs(p.ToCents()-701.955000865) > 1e-6 {
		t.Fatalf("unexpected Pa cents: %v", p.ToCents())
	}

	paHz, err := ShrutiFrequencyHz(13, 240.0, 0)
	if err != nil || math.Abs(paHz-360.0) > 1e-12 {
		t.Fatalf("Pa Hz = %v (%v)", paHz, err)
	}
	saUpperHz, err := ShrutiFrequencyHz(0, 240.0, 1)
	if err != nil || math.Abs(saUpperHz-480.0) > 1e-12 {
		t.Fatalf("upper Sa Hz = %v (%v)", saUpperHz, err)
	}

	// Uint128 helpers coverage
	bigA := Uint128{Hi: 6, Lo: 12}
	bigB := Uint128{Hi: 4, Lo: 8}
	gBig := GcdU128(bigA, bigB)
	if gBig != (Uint128{Hi: 2, Lo: 4}) {
		t.Fatalf("GcdU128({6,12}, {4,8}) = %+v", gBig)
	}
	if _, ok := (Uint128{Hi: 1 << 63, Lo: 0}).checkedMul2(); ok {
		t.Fatal("expected checkedMul2 overflow")
	}
	if _, ok := (Uint128{Hi: math.MaxUint64, Lo: 0}).mul64(2); ok {
		t.Fatal("expected mul64 hi2 overflow")
	}
	if _, ok := (Uint128{Hi: 1 << 63, Lo: 1 << 63}).mul64(2); ok {
		t.Fatal("expected mul64 carry overflow")
	}
	if prod, ok := u128From64(3).mul64(4); !ok || prod != u128From64(12) {
		t.Fatalf("unexpected mul64 result: %+v %v", prod, ok)
	}
	if q, r := divModU128(u128From64(5), Uint128{}); !q.isZero() || !r.isZero() {
		t.Fatal("expected zero for zero divisor")
	}
	if q, r := divModU128(u128From64(5), Uint128{Hi: 1, Lo: 0}); !q.isZero() || r != u128From64(5) {
		t.Fatal("expected quotient 0 when a < b")
	}
}

func TestSCLRoundTripAndWrapping(t *testing.T) {
	sclText := Export22ShrutiSCL()
	scale, err := ParseSCL(sclText)
	if err != nil {
		t.Fatalf("ParseSCL(22-shruti) failed: %v", err)
	}
	if scale.Description != "22-Shruti" || len(scale.Degrees) != 22 {
		t.Fatalf("unexpected scale metadata: %+v", scale)
	}
	if scale.Degrees[0] != NewSclPitchRatio(RationalRatio{256, 243}) {
		t.Fatalf("unexpected degree 0: %+v", scale.Degrees[0])
	}
	if scale.Degrees[21] != NewSclPitchRatio(RationalRatio{2, 1}) {
		t.Fatalf("unexpected degree 21: %+v", scale.Degrees[21])
	}
	hz, err := scale.FrequencyForDegree(240.0, 13)
	if err != nil || math.Abs(hz-360.0) > 1e-10 {
		t.Fatalf("degree 13 freq = %v (%v)", hz, err)
	}
	// Negative Euclidean degree wrapping
	hzLow, err := scale.FrequencyForDegree(240.0, -9) // -1 octave + degree 13
	if err != nil || math.Abs(hzLow-180.0) > 1e-10 {
		t.Fatalf("degree -9 freq = %v (%v)", hzLow, err)
	}
	hzZero, err := scale.FrequencyForDegree(240.0, 0)
	if err != nil || math.Abs(hzZero-240.0) > 1e-10 {
		t.Fatalf("degree 0 freq = %v (%v)", hzZero, err)
	}

	// Cents and integers with inline comments and CRLF
	doc := "! 12-TET\r\n12-tone equal\r\n3\r\n100.0 ! m2\r\n200.0\r\n2\r\n\r\n"
	s2, err := ParseSCL(doc)
	if err != nil || len(s2.Degrees) != 3 {
		t.Fatalf("ParseSCL cents failed: %v", err)
	}
	if math.Abs(s2.Degrees[0].ToCents()-100.0) > 1e-9 || math.Abs(s2.Degrees[2].ToCents()-1200.0) > 1e-9 {
		t.Fatalf("unexpected ToCents: %+v", s2.Degrees)
	}
	if _, err := s2.FrequencyForDegree(240.0, 1025); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected degree > 1024 rejection")
	}
	// Long description truncated cleanly on UTF-8 boundary
	longDesc := strings.Repeat("स", 200) + "\n0\n"
	sDesc, err := ParseSCL(longDesc)
	if err != nil || len(sDesc.Description) > MaxSCLDescriptionBytes {
		t.Fatalf("long desc failed: len=%d err=%v", len(sDesc.Description), err)
	}
}

func TestMelakartaThaatRagaAndTala(t *testing.T) {
	// Swara methods & Thaat table
	for i := range 12 {
		sw := Swara(i)
		if sw.Symbol() == "?" || sw.DefaultShrutiIndex() >= ShrutiCount {
			t.Fatalf("invalid swara %d", i)
		}
	}
	if Swara(99).Symbol() != "?" || Swara(99).DefaultShrutiIndex() != 0 {
		t.Fatal("expected fallback for unknown Swara")
	}
	thaats := ThaatTable()
	for i, th := range thaats {
		if got := GetThaatInfo(th.Thaat); got.Name != th.Name {
			t.Fatalf("thaat %d mismatch", i)
		}
	}
	if GetThaatInfo(Thaat(99)).Name != "Bilawal" {
		t.Fatal("expected default Bilawal for unknown Thaat")
	}

	// 72 Melakartas + Chakras + Names
	chakras := ChakraNames()
	mNames := MelakartaNames()
	for num := uint8(1); num <= MelakartaCount; num++ {
		info, err := GetMelakartaInfo(num)
		if err != nil || info.Number != num || info.Name != mNames[num-1] || info.ChakraName != chakras[(num-1)/6] {
			t.Fatalf("Melakarta %d failed: %+v (%v)", num, info, err)
		}
		if info.Swaras.R < 1 || info.Swaras.R > info.Swaras.G || info.Swaras.G > 3 ||
			(info.Swaras.M != 1 && info.Swaras.M != 2) ||
			info.Swaras.D < 1 || info.Swaras.D > info.Swaras.N || info.Swaras.N > 3 {
			t.Fatalf("Melakarta %d invalid swaras: %+v", num, info.Swaras)
		}
		for _, sh := range info.ShrutiIndices {
			if sh >= ShrutiCount {
				t.Fatalf("Melakarta %d invalid shruti %d", num, sh)
			}
		}
	}

	// Canonical Ragas
	ragas := CanonicalRagas()
	if len(ragas) != 17 {
		t.Fatalf("expected 17 canonical ragas, got %d", len(ragas))
	}
	for _, r := range ragas {
		if GetRaga(r.ID).Name != r.Name {
			t.Fatalf("GetRaga(%d) mismatch", r.ID)
		}
		ar, err := r.ArohaFrequenciesHz(DefaultSaHz)
		if err != nil || len(ar) != len(r.Aroha) {
			t.Fatalf("ArohaFrequenciesHz(%s) failed: %v", r.Name, err)
		}
		av, err := r.AvarohaFrequenciesHz(DefaultSaHz)
		if err != nil || len(av) != len(r.Avaroha) {
			t.Fatalf("AvarohaFrequenciesHz(%s) failed: %v", r.Name, err)
		}
		if _, err := r.Aroha[0].Ratio(); err != nil {
			t.Fatalf("step ratio failed for %s: %v", r.Name, err)
		}
	}
	if GetRaga(RagaId(99)).ID != RagaYaman {
		t.Fatal("expected Yaman fallback for unknown RagaId")
	}
	if dk, err := FindRagaByName("  DARBARI KANADA "); err != nil || dk.ID != RagaDarbariKanada {
		t.Fatalf("FindRagaByName failed: %+v (%v)", dk, err)
	}

	// Talas, Laya, Layakari, Tihai
	if LayaVilambit.DefaultBPM() != 45.0 || LayaMadhya.DefaultBPM() != 100.0 || LayaDrut.DefaultBPM() != 200.0 || Laya(99).DefaultBPM() != 100.0 {
		t.Fatal("unexpected Laya default BPM")
	}
	for _, lk := range []Layakari{LayakariBarabar, LayakariDugun, LayakariTigun, LayakariChaugun, LayakariAadi, LayakariKuadi, LayakariBiadi, Layakari(99)} {
		if lk.Ratio().Num == 0 || lk.Ratio().Den == 0 {
			t.Fatalf("invalid Layakari ratio for %d", lk)
		}
	}
	talas := CanonicalTalas()
	if len(talas) != 12 {
		t.Fatalf("expected 12 canonical talas, got %d", len(talas))
	}
	for _, tl := range talas {
		if GetTala(tl.ID).Name != tl.Name {
			t.Fatalf("GetTala(%d) mismatch", tl.ID)
		}
		var sum uint8
		for _, d := range tl.Divisions {
			sum += d.Beats
		}
		if sum != tl.TotalBeats || len(tl.BeatMarkers()) != int(tl.TotalBeats) {
			t.Fatalf("Tala %s beat mismatch", tl.Name)
		}
		sec, err := tl.CycleDurationSeconds(120.0, LayakariBarabar)
		if err != nil || sec <= 0 {
			t.Fatalf("Tala %s duration failed: %v", tl.Name, err)
		}
	}
	if GetTala(TalaId(99)).ID != TalaTeental {
		t.Fatal("expected Teental fallback for unknown TalaId")
	}

	for _, beats := range []uint64{3, 5, 6, 7, 8, 10, 12, 14, 16} {
		cands, err := FindTihaiCandidates(beats, 2, 4, true)
		if err != nil || len(cands) == 0 {
			t.Fatalf("FindTihaiCandidates(%d) failed: %v", beats, err)
		}
		for _, c := range cands {
			if c.Plan.StartBeat != 0 || (c.Plan.StartBeat+c.Plan.TotalSpan)%beats != 0 || c.Plan.TotalSpan != 3*c.PhraseBeats+2*c.GapBeats {
				t.Fatalf("invalid tihai candidate for %d: %+v", beats, c)
			}
		}
	}
	// Check non-exact start_beat candidates and MAX_TIHAI_RESULTS cap
	allCands, err := FindTihaiCandidates(1000, 10, 5, false)
	if err != nil || len(allCands) != MaxTihaiResults {
		t.Fatalf("expected MaxTihaiResults (%d), got %d (%v)", MaxTihaiResults, len(allCands), err)
	}
}

func TestOrnamentsAndMPEExporter(t *testing.T) {
	for _, mk := range []MeendKind{MeendLinear, MeendSmoothCosine, MeendEasedQuadratic} {
		curve, err := GenerateMeendCurve(0.0, 203.91, 0.5, 64, mk)
		if err != nil || len(curve) != 64 || math.Abs(curve[0].PitchCents-0.0) > 1e-12 || math.Abs(curve[63].PitchCents-203.91) > 1e-9 {
			t.Fatalf("Meend(%d) failed: err=%v", mk, err)
		}
	}
	if _, err := GenerateMeendCurve(0.0, 100.0, 0.5, 1, MeendLinear); err != nil {
		t.Fatalf("1-sample Meend failed: %v", err)
	}
	if _, err := GenerateMeendCurve(0.0, 100.0, 0.5, 8, MeendKind(99)); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected unknown MeendKind error")
	}

	gamaka, err := GenerateGamakaCurve(0.0, 100.0, 6.0, 0.5, 32)
	if err != nil || len(gamaka) != 32 {
		t.Fatalf("Gamaka failed: %v", err)
	}
	andolan, err := GenerateAndolanCurve(0.0, 40.0, 2.0, 0.5, 32)
	if err != nil || len(andolan) != 32 {
		t.Fatalf("Andolan failed: %v", err)
	}
	kan, err := GenerateKanSwarCurve(386.31, 203.91, 0.2, 0.4, 32)
	if err != nil || math.Abs(kan[0].PitchCents-386.31) > 1e-9 || math.Abs(kan[31].PitchCents-203.91) > 1e-9 {
		t.Fatalf("KanSwar failed: %v", err)
	}

	events, err := ConfigureLowerZone(4, DefaultMPEBendRangeSemitones)
	if err != nil || len(events) != 6 {
		t.Fatalf("ConfigureLowerZone failed: %v", err)
	}
	noteEvents, err := ExportOrnamentNote(1, 60, 100, gamaka, DefaultMPEBendRangeSemitones)
	if err != nil {
		t.Fatalf("ExportOrnamentNote failed: %v", err)
	}
	events = append(events, noteEvents...)
	raw, err := EncodeMIDIMessages(events)
	if err != nil || len(raw) == 0 || len(raw) > MaxMPEBytes || raw[0] != 0xB0 || raw[len(raw)-3] != 0x81 {
		t.Fatalf("EncodeMIDIMessages failed: len=%d err=%v", len(raw), err)
	}
}

func TestCoverageCompleteness(t *testing.T) {
	// Ornament clamping & validation edges
	if pts, err := GenerateGamakaCurve(4800, 1200, 5, 1, 16); err != nil || len(pts) != 16 {
		t.Fatalf("Gamaka upper clamp failed: %v", err)
	}
	if pts, err := GenerateGamakaCurve(-4800, 1200, 5, 1, 16); err != nil || len(pts) != 16 {
		t.Fatalf("Gamaka lower clamp failed: %v", err)
	}
	if _, err := GenerateGamakaCurve(0, 50, 5, 0, 8); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected Gamaka duration 0 error")
	}
	if _, err := GenerateAndolanCurve(0, 50, 5, 0, 8); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected Andolan duration 0 error")
	}
	if _, err := GenerateKanSwarCurve(100, 0, 0.2, 0, 8); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected KanSwar duration 0 error")
	}

	// MPE float64 endpoint clamping & unitToMidi7 edges
	if v, err := MpePitchBend14BitFloat64(-4800.0, 48); err != nil || v != 0 {
		t.Fatalf("expected 0, got %d (%v)", v, err)
	}
	if v, err := MpePitchBend14BitFloat64(4800.0, 48); err != nil || v != MIDIPitchBendMax {
		t.Fatalf("expected %d, got %d (%v)", MIDIPitchBendMax, v, err)
	}
	if unitToMidi7(-0.5) != 0 || unitToMidi7(1.5) != 127 {
		t.Fatal("unexpected unitToMidi7 clamp")
	}

	// Shruti & RationalRatio Cmp/underflow/error branches
	if _, err := ShrutiFrequencyHz(22, 240.0, 0); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected ShrutiFrequencyHz(22) error")
	}
	if (RationalRatio{1, 2}).Cmp(RationalRatio{2, 4}) >= 0 || (RationalRatio{2, 4}).Cmp(RationalRatio{1, 2}) <= 0 {
		t.Fatal("unexpected Cmp tie-break on Num")
	}
	if (RationalRatio{1, 2}).Cmp(RationalRatio{1, 2}) != 0 {
		t.Fatal("expected Cmp == 0")
	}
	if hz, err := (RationalRatio{1, math.MaxUint64}).ToFrequencyHz(20.0, -8); err != nil || hz <= 0 {
		t.Fatalf("unexpected tiny frequency result: %v (%v)", hz, err)
	}

	// Raga stepsFrequenciesHz error path
	badRaga := Raga{Aroha: []SwaraStep{{SwaraSa, 22, 0}}, Avaroha: []SwaraStep{{SwaraSa, 22, 0}}}
	if _, err := badRaga.ArohaFrequenciesHz(DefaultSaHz); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected ArohaFrequenciesHz error")
	}
	if _, err := badRaga.AvarohaFrequenciesHz(DefaultSaHz); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected AvarohaFrequenciesHz error")
	}

	// Tala checked arithmetic helpers
	if _, ok := checkedMulU64(math.MaxUint64, 2); ok {
		t.Fatal("expected checkedMulU64 overflow")
	}
	if v, ok := checkedMulU64(0, 5); !ok || v != 0 {
		t.Fatal("expected checkedMulU64 zero")
	}
	if _, ok := checkedAddU64(math.MaxUint64, 1); ok {
		t.Fatal("expected checkedAddU64 overflow")
	}
}
