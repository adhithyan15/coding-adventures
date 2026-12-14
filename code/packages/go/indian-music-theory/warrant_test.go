package indianmusictheory

import (
	"errors"
	"testing"
)

// Pure oracle models matching code/specs/indian-music-theory.warrant verbatim.

var warrantShrutiNums = [22]uint64{
	1, 256, 16, 10, 9, 32, 6, 5,
	81, 4, 27, 45, 729, 3, 128,
	8, 5, 27, 16, 9, 15, 243,
}

var warrantShrutiDens = [22]uint64{
	1, 243, 15, 9, 8, 27, 5, 4,
	64, 3, 20, 32, 512, 2, 81,
	5, 3, 16, 9, 5, 8, 128,
}

func shrutiRatioModel(i uint8) (RationalRatio, ErrorKind, bool) {
	if i >= 22 {
		return RationalRatio{}, ErrKindInvalidInput, false
	}
	return RationalRatio{Num: warrantShrutiNums[i], Den: warrantShrutiDens[i]}, 0, true
}

func melakartaSwarasModel(number uint8) (MelakartaSwaras, ErrorKind, bool) {
	if number == 0 || number > 72 {
		return MelakartaSwaras{}, ErrKindInvalidInput, false
	}
	z := number - 1
	p := (z % 36) / 6
	u := z % 6
	var r uint8 = 3
	if p < 3 {
		r = 1
	} else if p < 5 {
		r = 2
	}
	var g uint8 = 3
	if p == 0 {
		g = 1
	} else if p == 1 || p == 3 {
		g = 2
	}
	var m uint8 = 2
	if number <= 36 {
		m = 1
	}
	var d uint8 = 3
	if u < 3 {
		d = 1
	} else if u < 5 {
		d = 2
	}
	var n uint8 = 3
	if u == 0 {
		n = 1
	} else if u == 1 || u == 3 {
		n = 2
	}
	return MelakartaSwaras{R: r, G: g, M: m, D: d, N: n}, 0, true
}

func tihaiSolveModel(t, p, g uint64) (TihaiPlan, ErrorKind, bool) {
	if t < 1 || t > 1000000 || p < 1 || p > 1000000 || g > 1000000 {
		return TihaiPlan{}, ErrKindInvalidInput, false
	}
	s := 3*p + 2*g
	c := (s + t - 1) / t
	start := (c*t - s) % t
	return TihaiPlan{TotalSpan: s, CyclesSpanned: c, StartBeat: start}, 0, true
}

func mpePitchBendModel(cents int64, bendRange uint8) (PitchBend14, ErrorKind, bool) {
	if bendRange == 0 || bendRange > 96 {
		return PitchBend14{}, ErrKindInvalidInput, false
	}
	maxC := int64(bendRange) * 100
	if cents < -maxC || cents > maxC {
		return PitchBend14{}, ErrKindInvalidInput, false
	}
	v := 8192 + (cents*8192)/maxC
	if v < 0 {
		v = 0
	} else if v > 16383 {
		v = 16383
	}
	return PitchBend14{Value: uint16(v)}, 0, true
}

func assertTheoryResult[T comparable](t *testing.T, label string, got T, err error, want T, wantKind ErrorKind, wantOk bool) {
	t.Helper()
	if wantOk {
		if err != nil {
			t.Fatalf("%s: unexpected error %v", label, err)
		}
		if got != want {
			t.Fatalf("%s: got %+v, want %+v", label, got, want)
		}
		return
	}
	if err == nil {
		t.Fatalf("%s: expected error %s, got %+v", label, wantKind, got)
	}
	var mte *MusicTheoryError
	if !errors.As(err, &mte) || mte.Kind != wantKind {
		t.Fatalf("%s: got err %v, want kind %s", label, err, wantKind)
	}
}

func TestWarrantExamples(t *testing.T) {
	// Shruti examples
	r, err := ShrutiRatio(0)
	assertTheoryResult(t, "shruti_0_sa", r, err, RationalRatio{1, 1}, 0, true)
	r, err = ShrutiRatio(7)
	assertTheoryResult(t, "shruti_7_antara_ga", r, err, RationalRatio{5, 4}, 0, true)
	r, err = ShrutiRatio(13)
	assertTheoryResult(t, "shruti_13_pa", r, err, RationalRatio{3, 2}, 0, true)
	r, err = ShrutiRatio(21)
	assertTheoryResult(t, "shruti_21_n2", r, err, RationalRatio{243, 128}, 0, true)
	r, err = ShrutiRatio(22)
	assertTheoryResult(t, "shruti_22_rejected", r, err, RationalRatio{}, ErrKindInvalidInput, false)

	// Melakarta examples
	ms, err := GetMelakartaSwaras(1)
	assertTheoryResult(t, "melakarta_1_kanakangi", ms, err, MelakartaSwaras{1, 1, 1, 1, 1}, 0, true)
	ms, err = GetMelakartaSwaras(15)
	assertTheoryResult(t, "melakarta_15_mayamalavagowla", ms, err, MelakartaSwaras{1, 3, 1, 1, 3}, 0, true)
	ms, err = GetMelakartaSwaras(29)
	assertTheoryResult(t, "melakarta_29_shankarabharanam", ms, err, MelakartaSwaras{2, 3, 1, 2, 3}, 0, true)
	ms, err = GetMelakartaSwaras(65)
	assertTheoryResult(t, "melakarta_65_mechakalyani", ms, err, MelakartaSwaras{2, 3, 2, 2, 3}, 0, true)
	ms, err = GetMelakartaSwaras(72)
	assertTheoryResult(t, "melakarta_72_rasikapriya", ms, err, MelakartaSwaras{3, 3, 2, 3, 3}, 0, true)
	ms, err = GetMelakartaSwaras(0)
	assertTheoryResult(t, "melakarta_0_rejected", ms, err, MelakartaSwaras{}, ErrKindInvalidInput, false)
	ms, err = GetMelakartaSwaras(73)
	assertTheoryResult(t, "melakarta_73_rejected", ms, err, MelakartaSwaras{}, ErrKindInvalidInput, false)

	// Tihai examples
	tp, err := TihaiSolve(16, 5, 1)
	assertTheoryResult(t, "tihai_teental_5_1", tp, err, TihaiPlan{17, 2, 15}, 0, true)
	tp, err = TihaiSolve(16, 4, 2)
	assertTheoryResult(t, "tihai_teental_exact_cycle", tp, err, TihaiPlan{16, 1, 0}, 0, true)
	tp, err = TihaiSolve(0, 4, 0)
	assertTheoryResult(t, "tihai_zero_beats_rejected", tp, err, TihaiPlan{}, ErrKindInvalidInput, false)
	tp, err = TihaiSolve(16, 0, 1)
	assertTheoryResult(t, "tihai_zero_phrase_rejected", tp, err, TihaiPlan{}, ErrKindInvalidInput, false)

	// MPE examples
	pb, err := MpePitchBend14BitRecord(0, 48)
	assertTheoryResult(t, "mpe_center_zero", pb, err, PitchBend14{8192}, 0, true)
	pb, err = MpePitchBend14BitRecord(4800, 48)
	assertTheoryResult(t, "mpe_max_48_st", pb, err, PitchBend14{16383}, 0, true)
	pb, err = MpePitchBend14BitRecord(-4800, 48)
	assertTheoryResult(t, "mpe_min_48_st", pb, err, PitchBend14{0}, 0, true)
	pb, err = MpePitchBend14BitRecord(0, 0)
	assertTheoryResult(t, "mpe_zero_range_rejected", pb, err, PitchBend14{}, ErrKindInvalidInput, false)
	pb, err = MpePitchBend14BitRecord(4801, 48)
	assertTheoryResult(t, "mpe_out_of_range_rejected", pb, err, PitchBend14{}, ErrKindInvalidInput, false)
}

func TestWarrantClaims(t *testing.T) {
	// Exhaustive Shruti claims over all 256 uint8 inputs
	for i := range 256 {
		idx := uint8(i)
		got, err := ShrutiRatio(idx)
		want, wk, ok := shrutiRatioModel(idx)
		assertTheoryResult(t, "shruti_all_u8", got, err, want, wk, ok)
		if idx < 22 && (got.Den < 1 || got.Num < got.Den || got.Num >= 2*got.Den) {
			t.Fatalf("shruti %d out of octave: %+v", idx, got)
		}
	}

	// Exhaustive Melakarta claims over all 256 uint8 inputs
	for i := range 256 {
		num := uint8(i)
		got, err := GetMelakartaSwaras(num)
		want, wk, ok := melakartaSwarasModel(num)
		assertTheoryResult(t, "melakarta_all_u8", got, err, want, wk, ok)
		if num >= 1 && num <= 72 {
			if got.R < 1 || got.R > got.G || got.G > 3 || (got.M != 1 && got.M != 2) || got.D < 1 || got.D > got.N || got.N > 3 {
				t.Fatalf("melakarta %d invalid ordering: %+v", num, got)
			}
		}
	}

	// Tihai claims
	totals := []uint64{0, 1, 3, 7, 16, 1000, 1_000_000, 1_000_001}
	phrases := []uint64{0, 1, 4, 15, 1000, 1_000_000, 1_000_001}
	gaps := []uint64{0, 1, 5, 1000, 1_000_000, 1_000_001}
	for _, tb := range totals {
		for _, pb := range phrases {
			// bedam (gap = 0)
			got, err := TihaiSolve(tb, pb, 0)
			want, wk, ok := tihaiSolveModel(tb, pb, 0)
			assertTheoryResult(t, "tihai_bedam", got, err, want, wk, ok)
			// lands on sam (gap = 1)
			if tb >= 1 && tb <= 1_000_000 && pb >= 1 && pb <= 1_000_000 {
				plan, err := TihaiSolve(tb, pb, 1)
				if err != nil || (plan.StartBeat+plan.TotalSpan)%tb != 0 || plan.CyclesSpanned < 1 {
					t.Fatalf("tihai_lands_on_sam(%d, %d) failed: %+v (%v)", tb, pb, plan, err)
				}
			}
		}
	}
	for _, pb := range phrases {
		for _, gb := range gaps {
			got, err := TihaiSolve(16, pb, gb)
			want, wk, ok := tihaiSolveModel(16, pb, gb)
			assertTheoryResult(t, "tihai_teental", got, err, want, wk, ok)
		}
	}
	if _, err := TihaiSolve(16, 4, 1_000_001); !errors.Is(err, ErrInvalidInput) {
		t.Fatal("expected oversized gap rejection")
	}

	// MPE pitch bend claims
	centsSamples := []int64{-10000, -4801, -4800, -2400, -1, 0, 1, 2400, 4800, 4801, 10000}
	for br := 0; br <= 100; br += 4 {
		for _, c := range centsSamples {
			got, err := MpePitchBend14BitRecord(c, uint8(br))
			want, wk, ok := mpePitchBendModel(c, uint8(br))
			assertTheoryResult(t, "mpe_pitch_bend", got, err, want, wk, ok)
			if err == nil && got.Value > 16383 {
				t.Fatalf("mpe_pitch_bend exceeded 16383: %d", got.Value)
			}
		}
	}
}
