package storageleveldbsequencespan

import (
	"math"
	"math/big"
	"math/rand"
	"testing"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
)

func TestAdmitBoundariesAndRefusalPrecedence(t *testing.T) {
	max := storageleveldbinternalkey.MaxSequence
	for _, test := range []struct {
		name       string
		first      uint64
		operations uint64
		want       Span
		err        error
	}{
		{"first rejected before empty count", max + 1, 0, Span{}, ErrFirstSequence},
		{"empty zero", 0, 0, Span{}, nil},
		{"empty maximum", max, 0, Span{}, nil},
		{"single maximum", max, 1, Span{First: max, Last: max, Present: true}, nil},
		{"full allowed width from zero", 0, max + 1, Span{First: 0, Last: max, Present: true}, nil},
		{"exact end from one", 1, max, Span{First: 1, Last: max, Present: true}, nil},
		{"one beyond maximum", 0, max + 2, Span{}, ErrSequenceSpan},
		{"maximum first plus two", max, 2, Span{}, ErrSequenceSpan},
		{"full uint64 count", 0, math.MaxUint64, Span{}, ErrSequenceSpan},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Admit(test.first, test.operations)
			if got != test.want || err != test.err {
				t.Fatalf("Admit(%d,%d)=(%+v,%v), want %+v/%v", test.first, test.operations, got, err, test.want, test.err)
			}
		})
	}
}

func TestAdmitMatchesIndependentWideArithmetic(t *testing.T) {
	max := new(big.Int).SetUint64(storageleveldbinternalkey.MaxSequence)
	random := rand.New(rand.NewSource(0x22_20))
	for index := 0; index < 20000; index++ {
		first := random.Uint64() % (storageleveldbinternalkey.MaxSequence + 3)
		operations := random.Uint64()
		if index%3 == 0 {
			operations = random.Uint64() % 16
		}
		got, err := Admit(first, operations)
		if first > storageleveldbinternalkey.MaxSequence {
			if err != ErrFirstSequence || got != (Span{}) {
				t.Fatalf("first precedence case %d=(%+v,%v)", index, got, err)
			}
			continue
		}
		if operations == 0 {
			if err != nil || got != (Span{}) {
				t.Fatalf("empty case %d=(%+v,%v)", index, got, err)
			}
			continue
		}
		last := new(big.Int).Add(new(big.Int).SetUint64(first), new(big.Int).SetUint64(operations-1))
		if last.Cmp(max) > 0 {
			if err != ErrSequenceSpan || got != (Span{}) {
				t.Fatalf("overflow case %d=(%+v,%v), last=%s", index, got, err, last)
			}
			continue
		}
		if err != nil || got != (Span{First: first, Last: last.Uint64(), Present: true}) {
			t.Fatalf("valid case %d=(%+v,%v), last=%s", index, got, err, last)
		}
	}
}

func TestAdmitAllocatesNothing(t *testing.T) {
	allocations := testing.AllocsPerRun(100, func() {
		_, _ = Admit(storageleveldbinternalkey.MaxSequence-7, 8)
	})
	if allocations != 0 {
		t.Fatalf("Admit allocated %.1f objects", allocations)
	}
}

func FuzzAdmit(f *testing.F) {
	f.Add(uint64(0), uint64(0))
	f.Add(storageleveldbinternalkey.MaxSequence, uint64(1))
	f.Add(storageleveldbinternalkey.MaxSequence+1, uint64(0))
	f.Add(uint64(1), storageleveldbinternalkey.MaxSequence)
	f.Fuzz(func(t *testing.T, first, operations uint64) {
		got, err := Admit(first, operations)
		if first > storageleveldbinternalkey.MaxSequence {
			if err != ErrFirstSequence || got != (Span{}) {
				t.Fatalf("invalid first=(%+v,%v)", got, err)
			}
			return
		}
		if operations == 0 {
			if err != nil || got != (Span{}) {
				t.Fatalf("empty=(%+v,%v)", got, err)
			}
			return
		}
		if operations-1 > storageleveldbinternalkey.MaxSequence-first {
			if err != ErrSequenceSpan || got != (Span{}) {
				t.Fatalf("overflow=(%+v,%v)", got, err)
			}
			return
		}
		if err != nil || !got.Present || got.First != first || got.Last != first+(operations-1) {
			t.Fatalf("admitted=(%+v,%v)", got, err)
		}
	})
}
