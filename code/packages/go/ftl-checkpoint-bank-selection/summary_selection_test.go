package ftlcheckpointbankselection

import (
	"encoding/binary"
	"errors"
	"math"
	"testing"

	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
)

func TestChooseSummaryPresenceAndOrdering(t *testing.T) {
	cases := []struct {
		name string
		a    Summary
		hasA bool
		b    Summary
		hasB bool
		bank ftlcheckpointlayout.Bank
		want error
	}{
		{name: "neither present", a: Summary{LogicalPages: 2}, b: Summary{LogicalPages: 3}, want: ErrNoAuthority},
		{name: "only A ignores summary fields", a: Summary{LogicalPages: -1, Generation: math.MaxUint64}, hasA: true, b: Summary{Generation: math.MaxUint64}, bank: ftlcheckpointlayout.BankA},
		{name: "only B ignores summary fields", a: Summary{LogicalPages: -1}, b: Summary{LogicalPages: 99, Generation: 0}, hasB: true, bank: ftlcheckpointlayout.BankB},
		{name: "higher unsigned A", a: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: math.MaxUint64, MixedSequence: 8}, hasA: true, b: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: 1, MixedSequence: 8}, hasB: true, bank: ftlcheckpointlayout.BankA},
		{name: "higher unsigned B", a: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: 1, MixedSequence: 5}, hasA: true, b: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: math.MaxUint64, MixedSequence: 6}, hasB: true, bank: ftlcheckpointlayout.BankB},
		{name: "adjacent rank stable", a: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: 8, MixedSequence: math.MaxUint64}, hasA: true, b: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: 9, MixedSequence: math.MaxUint64}, hasB: true, bank: ftlcheckpointlayout.BankB},
		{name: "geometry before generation and rank", a: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: 9, MixedSequence: 12}, hasA: true, b: Summary{LogicalPages: 5, PhysicalPages: 9, Generation: 9, MixedSequence: 2}, hasB: true, want: ErrGeometryMismatch},
		{name: "generation before rank", a: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: 9, MixedSequence: 12}, hasA: true, b: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: 9, MixedSequence: 2}, hasB: true, want: ErrAmbiguousGeneration},
		{name: "A newer rank regression", a: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: 9, MixedSequence: 2}, hasA: true, b: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: 8, MixedSequence: 12}, hasB: true, want: ErrMixedSequenceRegression},
		{name: "B newer rank regression", a: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: 8, MixedSequence: 12}, hasA: true, b: Summary{LogicalPages: 4, PhysicalPages: 9, Generation: 9, MixedSequence: 2}, hasB: true, want: ErrMixedSequenceRegression},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := Choose(tc.a, tc.hasA, tc.b, tc.hasB)
			if err != tc.want || got != tc.bank {
				t.Fatalf("Choose(%#v,%v,%#v,%v)=%d,%v want %d,%v", tc.a, tc.hasA, tc.b, tc.hasB, got, err, tc.bank, tc.want)
			}
		})
	}
}

func TestChooseSummaryPrecedenceWithAbsentBanks(t *testing.T) {
	if bank, err := Choose(Summary{LogicalPages: 1, Generation: 4}, false, Summary{LogicalPages: 9, Generation: 4}, false); bank != 0 || err != ErrNoAuthority {
		t.Fatalf("absent summaries: bank=%d err=%v", bank, err)
	}
	if bank, err := Choose(Summary{LogicalPages: 1, Generation: 4}, true, Summary{LogicalPages: 9, Generation: 4}, false); bank != ftlcheckpointlayout.BankA || err != nil {
		t.Fatalf("sole A must be admitted without pairwise validation: bank=%d err=%v", bank, err)
	}
}

func TestCleanSummaryChoosesHigherGenerationControl(t *testing.T) {
	a := Summary{LogicalPages: 3, PhysicalPages: 8, Generation: math.MaxUint64, MixedSequence: 14}
	b := Summary{LogicalPages: 3, PhysicalPages: 8, Generation: math.MaxUint64 - 1, MixedSequence: 14}
	got, err := Choose(a, true, b, true)
	if err != nil || got != ftlcheckpointlayout.BankA {
		t.Fatalf("higher unsigned generation must be selected: bank=%d err=%v", got, err)
	}
}

func TestCleanSummaryRejectsMixedSequenceRegressionControl(t *testing.T) {
	a := Summary{LogicalPages: 3, PhysicalPages: 8, Generation: 9, MixedSequence: 14}
	b := Summary{LogicalPages: 3, PhysicalPages: 8, Generation: 8, MixedSequence: 15}
	got, err := Choose(a, true, b, true)
	if got != 0 || !errors.Is(err, ErrMixedSequenceRegression) {
		t.Fatalf("newer summary must not regress mixed sequence: bank=%d err=%v", got, err)
	}
}

func FuzzChooseSummary(f *testing.F) {
	for _, seed := range [][]byte{
		make([]byte, 37),
		append(make([]byte, 36), 3),
		append(make([]byte, 36), 2),
		append(make([]byte, 36), 1),
	} {
		f.Add(seed)
	}
	maxA, maxB := make([]byte, 37), make([]byte, 37)
	binary.LittleEndian.PutUint64(maxA[2:10], math.MaxUint64)
	binary.LittleEndian.PutUint64(maxA[10:18], 4)
	binary.LittleEndian.PutUint64(maxB[20:28], math.MaxUint64-1)
	binary.LittleEndian.PutUint64(maxB[28:36], 3)
	maxA[36], maxB[36] = 3, 3
	f.Add(maxA)
	f.Add(maxB)
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) < 37 {
			return
		}
		a := Summary{LogicalPages: int64(int8(input[0])), PhysicalPages: int64(int8(input[1])), Generation: binary.LittleEndian.Uint64(input[2:10]), MixedSequence: binary.LittleEndian.Uint64(input[10:18])}
		b := Summary{LogicalPages: int64(int8(input[18])), PhysicalPages: int64(int8(input[19])), Generation: binary.LittleEndian.Uint64(input[20:28]), MixedSequence: binary.LittleEndian.Uint64(input[28:36])}
		hasA, hasB := input[36]&1 != 0, input[36]&2 != 0
		wantBank, wantErr := modelChoose(a, hasA, b, hasB)
		gotBank, gotErr := Choose(a, hasA, b, hasB)
		if gotBank != wantBank || gotErr != wantErr {
			t.Fatalf("Choose(%#v,%v,%#v,%v)=%d,%v model=%d,%v", a, hasA, b, hasB, gotBank, gotErr, wantBank, wantErr)
		}
	})
}

func modelChoose(a Summary, hasA bool, b Summary, hasB bool) (ftlcheckpointlayout.Bank, error) {
	if hasA == hasB {
		if !hasA {
			return 0, ErrNoAuthority
		}
		if a.LogicalPages != b.LogicalPages || a.PhysicalPages != b.PhysicalPages {
			return 0, ErrGeometryMismatch
		}
		if a.Generation == b.Generation {
			return 0, ErrAmbiguousGeneration
		}
		if a.Generation < b.Generation {
			if b.MixedSequence < a.MixedSequence {
				return 0, ErrMixedSequenceRegression
			}
			return ftlcheckpointlayout.BankB, nil
		}
		if a.MixedSequence < b.MixedSequence {
			return 0, ErrMixedSequenceRegression
		}
		return ftlcheckpointlayout.BankA, nil
	}
	if hasA {
		return ftlcheckpointlayout.BankA, nil
	}
	return ftlcheckpointlayout.BankB, nil
}
