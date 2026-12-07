package storageleveldbversionscalars

import (
	"math"
	"testing"

	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

func number(value uint64) storageleveldbversionedit.OptionalNumber {
	return storageleveldbversionedit.OptionalNumber{Present: true, Value: value}
}

func TestZeroAccumulatorAndMissingFieldPrecedence(t *testing.T) {
	var zero Accumulator
	if got, err := zero.Apply(storageleveldbversionedit.Edit{}); got != zero || err != ErrUnconfigured {
		t.Fatalf("zero Apply = %#v, %v", got, err)
	}
	if got, err := zero.Finish(); got != (Counters{}) || err != ErrUnconfigured {
		t.Fatalf("zero Finish = %#v, %v", got, err)
	}
	state := New("cmp")
	for _, step := range []struct {
		edit storageleveldbversionedit.Edit
		want error
	}{
		{storageleveldbversionedit.Edit{}, ErrMissingNextFileNumber},
		{storageleveldbversionedit.Edit{NextFileNumber: number(0)}, ErrMissingLogNumber},
		{storageleveldbversionedit.Edit{LogNumber: number(2)}, ErrMissingLastSequence},
	} {
		var err error
		state, err = state.Apply(step.edit)
		if err != nil {
			t.Fatal(err)
		}
		if counters, finishErr := state.Finish(); counters != (Counters{}) || finishErr != step.want {
			t.Fatalf("Finish = %#v, %v; want zero and %v", counters, finishErr, step.want)
		}
	}
	state, _ = state.Apply(storageleveldbversionedit.Edit{LogNumber: number(2)})
	if counters, err := state.Finish(); counters != (Counters{}) || err != ErrMissingLastSequence {
		t.Fatalf("missing last sequence = %#v, %v", counters, err)
	}
	state, _ = state.Apply(storageleveldbversionedit.Edit{LastSequence: number(3)})
	want := Counters{NextFileNumber: 0, LogNumber: 2, LastSequence: 3}
	if counters, err := state.Finish(); counters != want || err != nil {
		t.Fatalf("Finish = %#v, %v; want %#v", counters, err, want)
	}
}

func TestApplyLastDeclarationWinsAndIgnoresOtherFields(t *testing.T) {
	state := New("cmp")
	state, err := state.Apply(storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("cmp")},
		NextFileNumber: number(1), LogNumber: number(2), PrevLogNumber: number(3), LastSequence: number(4),
	})
	if err != nil {
		t.Fatal(err)
	}
	state, err = state.Apply(storageleveldbversionedit.Edit{
		NextFileNumber: number(math.MaxUint64), LogNumber: number(0), PrevLogNumber: number(math.MaxUint64), LastSequence: number(0),
		CompactPointers: []storageleveldbversionedit.CompactPointer{{Level: 1, Key: []byte("opaque")}},
		DeletedFiles:    []storageleveldbversionedit.DeletedFile{{Level: 2, Number: math.MaxUint64}},
		NewFiles:        []storageleveldbversionedit.NewFile{{Level: 3, Number: 1, FileSize: 2, Smallest: []byte("a"), Largest: []byte("z")}},
	})
	if err != nil {
		t.Fatal(err)
	}
	want := Counters{NextFileNumber: math.MaxUint64, LogNumber: 0, PrevLogNumber: math.MaxUint64, LastSequence: 0}
	if got, err := state.Finish(); got != want || err != nil {
		t.Fatalf("Finish = %#v, %v; want %#v", got, err, want)
	}
}

func TestComparatorMismatchIsAtomicAndBranchesAreIndependent(t *testing.T) {
	base := New("expected")
	base, err := base.Apply(storageleveldbversionedit.Edit{
		NextFileNumber: number(8), LogNumber: number(9), LastSequence: number(10),
	})
	if err != nil {
		t.Fatal(err)
	}
	original := base
	refused, err := base.Apply(storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("wrong")},
		NextFileNumber: number(100), LogNumber: number(101), PrevLogNumber: number(102), LastSequence: number(103),
	})
	if err != ErrComparatorMismatch || refused != original {
		t.Fatalf("mismatch transition = %#v, %v; original %#v", refused, err, original)
	}
	left, err := base.Apply(storageleveldbversionedit.Edit{PrevLogNumber: number(1)})
	if err != nil {
		t.Fatal(err)
	}
	right, err := base.Apply(storageleveldbversionedit.Edit{PrevLogNumber: number(2)})
	if err != nil {
		t.Fatal(err)
	}
	for _, test := range []struct {
		state Accumulator
		want  uint64
	}{{base, 0}, {left, 1}, {right, 2}} {
		got, err := test.state.Finish()
		if err != nil || got.PrevLogNumber != test.want {
			t.Fatalf("branch Finish = %#v, %v; want previous %d", got, err, test.want)
		}
	}
}

func TestComparatorPresenceAndEditBufferOwnership(t *testing.T) {
	state := New("")
	comparator := []byte{}
	state, err := state.Apply(storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: comparator},
		NextFileNumber: number(1), LogNumber: number(2), LastSequence: number(3),
	})
	if err != nil {
		t.Fatal(err)
	}
	comparator = append(comparator, 'x')
	if got, err := state.Finish(); err != nil || got != (Counters{NextFileNumber: 1, LogNumber: 2, LastSequence: 3}) {
		t.Fatalf("Finish after source mutation = %#v, %v", got, err)
	}
	if _, err := New("cmp").Apply(storageleveldbversionedit.Edit{Comparator: storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("cmp\x00")}}); err != ErrComparatorMismatch {
		t.Fatalf("exact comparator mismatch = %v", err)
	}
}

func TestAllRequiredFieldPresenceMasks(t *testing.T) {
	for mask := uint8(0); mask < 16; mask++ {
		edit := storageleveldbversionedit.Edit{}
		if mask&1 != 0 {
			edit.NextFileNumber = number(11)
		}
		if mask&2 != 0 {
			edit.LogNumber = number(22)
		}
		if mask&4 != 0 {
			edit.PrevLogNumber = number(33)
		}
		if mask&8 != 0 {
			edit.LastSequence = number(44)
		}
		state, err := New("cmp").Apply(edit)
		if err != nil {
			t.Fatal(err)
		}
		got, err := state.Finish()
		if mask&1 == 0 {
			if got != (Counters{}) || err != ErrMissingNextFileNumber {
				t.Fatalf("mask %04b Finish = %#v, %v", mask, got, err)
			}
		} else if mask&2 == 0 {
			if got != (Counters{}) || err != ErrMissingLogNumber {
				t.Fatalf("mask %04b Finish = %#v, %v", mask, got, err)
			}
		} else if mask&8 == 0 {
			if got != (Counters{}) || err != ErrMissingLastSequence {
				t.Fatalf("mask %04b Finish = %#v, %v", mask, got, err)
			}
		} else {
			wantPrev := uint64(0)
			if mask&4 != 0 {
				wantPrev = 33
			}
			want := Counters{NextFileNumber: 11, LogNumber: 22, PrevLogNumber: wantPrev, LastSequence: 44}
			if got != want || err != nil {
				t.Fatalf("mask %04b Finish = %#v, %v; want %#v", mask, got, err, want)
			}
		}
	}
}

func FuzzScalarApply(f *testing.F) {
	f.Add(uint8(0x0f), uint64(1), uint64(2), uint64(3), uint64(4))
	f.Add(uint8(0x07), uint64(math.MaxUint64), uint64(0), uint64(0), uint64(0))
	f.Add(uint8(0), uint64(0), uint64(0), uint64(0), uint64(0))
	f.Fuzz(func(t *testing.T, mask uint8, next, logNumber, previous, sequence uint64) {
		mask &= 0x0f
		edit := storageleveldbversionedit.Edit{}
		if mask&1 != 0 {
			edit.NextFileNumber = number(next)
		}
		if mask&2 != 0 {
			edit.LogNumber = number(logNumber)
		}
		if mask&4 != 0 {
			edit.PrevLogNumber = number(previous)
		}
		if mask&8 != 0 {
			edit.LastSequence = number(sequence)
		}
		state, err := New("cmp").Apply(edit)
		if err != nil {
			t.Fatal(err)
		}
		got, err := state.Finish()
		missing := error(nil)
		want := Counters{}
		switch {
		case mask&1 == 0:
			missing = ErrMissingNextFileNumber
		case mask&2 == 0:
			missing = ErrMissingLogNumber
		case mask&8 == 0:
			missing = ErrMissingLastSequence
		default:
			want = Counters{NextFileNumber: next, LogNumber: logNumber, LastSequence: sequence}
			if mask&4 != 0 {
				want.PrevLogNumber = previous
			}
		}
		if got != want || err != missing {
			t.Fatalf("mask %04b got %#v, %v; want %#v, %v", mask, got, err, want, missing)
		}
	})
}
