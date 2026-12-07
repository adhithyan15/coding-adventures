package storagesstindexsearch

import (
	"bytes"
	"encoding/binary"
	"errors"
	"sort"
	"sync"
	"testing"
)

func byteOrder(left, right []byte) (int, error) { return bytes.Compare(left, right), nil }

var (
	errDecode  = errors.New("comparator could not decode key")
	errCompare = errors.New("comparator fault")
)

func TestLowerBoundLinearOracle(t *testing.T) {
	keys := [][]byte{[]byte("a"), []byte("c"), []byte("f"), []byte("z")}
	index, err := New(keys, byteOrder)
	if err != nil {
		t.Fatal(err)
	}
	for _, query := range [][]byte{[]byte("0"), []byte("a"), []byte("b"), []byte("f"), []byte("zz"), {}} {
		wantIndex, wantFound, err := linearLowerBound(keys, query, byteOrder)
		if err != nil {
			t.Fatal(err)
		}
		gotIndex, gotFound, err := index.LowerBound(query)
		if err != nil || gotIndex != wantIndex || gotFound != wantFound {
			t.Fatalf("LowerBound(%q) = (%d,%v,%v), want (%d,%v,nil)", query, gotIndex, gotFound, err, wantIndex, wantFound)
		}
	}
	if index.Len() != len(keys) {
		t.Fatalf("Len() = %d, want %d", index.Len(), len(keys))
	}
}

func TestDescendingComparatorAndEmptyIndex(t *testing.T) {
	descending := func(left, right []byte) (int, error) { return bytes.Compare(right, left), nil }
	index, err := New([][]byte{[]byte("z"), []byte("m"), []byte("a")}, descending)
	if err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		query string
		index int
		found bool
	}{{"zz", 0, true}, {"z", 0, true}, {"n", 1, true}, {"m", 1, true}, {"0", 3, false}} {
		gotIndex, gotFound, err := index.LowerBound([]byte(tc.query))
		if err != nil || gotIndex != tc.index || gotFound != tc.found {
			t.Fatalf("descending LowerBound(%q) = (%d,%v,%v)", tc.query, gotIndex, gotFound, err)
		}
	}
	empty, err := New(nil, byteOrder)
	if err != nil {
		t.Fatal(err)
	}
	if index, found, err := empty.LowerBound([]byte("q")); err != nil || index != 0 || found {
		t.Fatalf("empty LowerBound = (%d,%v,%v)", index, found, err)
	}
}

func TestNewBoundsComparatorAndOrderRefusals(t *testing.T) {
	if got, err := New(nil, nil); got.Len() != 0 || err != ErrMissingComparator {
		t.Fatalf("missing comparator = len %d, err %v", got.Len(), err)
	}
	if got, found, err := (Index{}).LowerBound([]byte("x")); got != 0 || found || err != ErrMissingComparator {
		t.Fatalf("zero index = (%d,%v,%v)", got, found, err)
	}
	tooMany := make([][]byte, MaxKeys+1)
	if got, err := New(tooMany, byteOrder); got.Len() != 0 || err != ErrTooManyKeys {
		t.Fatalf("too many keys = len %d, err %v", got.Len(), err)
	}
	tooManyBytes := [][]byte{bytes.Repeat([]byte{'x'}, MaxKeyBytes+1)}
	if got, err := New(tooManyBytes, byteOrder); got.Len() != 0 || err != ErrTooManyKeyBytes {
		t.Fatalf("too many key bytes = len %d, err %v", got.Len(), err)
	}
	for _, keys := range [][][]byte{{[]byte("b"), []byte("a")}, {[]byte("a"), []byte("a")}} {
		if got, err := New(keys, byteOrder); got.Len() != 0 || err != ErrUnorderedKeys {
			t.Fatalf("unordered input = len %d, err %v", got.Len(), err)
		}
	}
	invalidReflexive := Comparator(func(left, right []byte) (int, error) {
		if bytes.Equal(left, right) {
			return 1, nil
		}
		return bytes.Compare(left, right), nil
	})
	if got, err := New([][]byte{[]byte("a")}, invalidReflexive); got.Len() != 0 || err != ErrInvalidOrder {
		t.Fatalf("nonreflexive comparator = len %d, err %v", got.Len(), err)
	}
	emptyWithInvalidOrder, err := New(nil, invalidReflexive)
	if err != nil {
		t.Fatal(err)
	}
	if position, found, err := emptyWithInvalidOrder.LowerBound([]byte("q")); position != 0 || found || err != ErrInvalidOrder {
		t.Fatalf("nonreflexive query = (%d,%v,%v)", position, found, err)
	}
}

func TestNewChecksByteLimitBeforeCallingComparator(t *testing.T) {
	calls := 0
	compare := Comparator(func(left, right []byte) (int, error) {
		calls++
		return bytes.Compare(left, right), nil
	})
	if got, err := New([][]byte{bytes.Repeat([]byte{1}, MaxKeyBytes+1)}, compare); err != ErrTooManyKeyBytes || got.Len() != 0 {
		t.Fatalf("oversized key = len %d, err %v", got.Len(), err)
	}
	if calls != 0 {
		t.Fatalf("oversized key invoked comparator %d times", calls)
	}
	if got, err := New(make([][]byte, MaxKeys+1), compare); err != ErrTooManyKeys || got.Len() != 0 || calls != 0 {
		t.Fatalf("over-count input = len %d, err %v, calls %d", got.Len(), err, calls)
	}
}

func TestNewExactKeyAndByteLimits(t *testing.T) {
	maxBytes := [][]byte{bytes.Repeat([]byte{'k'}, MaxKeyBytes)}
	index, err := New(maxBytes, byteOrder)
	if err != nil || index.Len() != 1 {
		t.Fatalf("exact byte limit = len %d, err %v", index.Len(), err)
	}
	keys := make([][]byte, MaxKeys)
	for i := range keys {
		keys[i] = []byte{byte(i >> 8), byte(i)}
	}
	index, err = New(keys, byteOrder)
	if err != nil || index.Len() != MaxKeys {
		t.Fatalf("exact key limit = len %d, err %v", index.Len(), err)
	}
}

func TestComparatorErrorsAndQueryValidation(t *testing.T) {
	keys := [][]byte{[]byte("a"), []byte("b"), []byte("c")}
	newErrComparator := Comparator(func(left, right []byte) (int, error) {
		if bytes.Equal(left, []byte("bad")) || bytes.Equal(right, []byte("bad")) {
			return 0, errDecode
		}
		return bytes.Compare(left, right), nil
	})
	if got, err := New([][]byte{[]byte("a"), []byte("bad")}, newErrComparator); got.Len() != 0 || err != errDecode {
		t.Fatalf("New comparator error = len %d, err %v", got.Len(), err)
	}
	index, err := New(keys, newErrComparator)
	if err != nil {
		t.Fatal(err)
	}
	if position, found, err := index.LowerBound([]byte("bad")); position != 0 || found || err != errDecode {
		t.Fatalf("bad query = (%d,%v,%v)", position, found, err)
	}
	searchFailure := false
	failing := Comparator(func(left, right []byte) (int, error) {
		if searchFailure && bytes.Equal(left, []byte("a")) && bytes.Equal(right, []byte("b")) {
			return 0, errCompare
		}
		return bytes.Compare(left, right), nil
	})
	index, err = New(keys, failing)
	if err != nil {
		t.Fatal(err)
	}
	searchFailure = true
	if position, found, err := index.LowerBound([]byte("b")); position != 0 || found || err != errCompare {
		t.Fatalf("search comparator error = (%d,%v,%v)", position, found, err)
	}
}

func TestNewDetachesKeysAndQueriesAreConcurrent(t *testing.T) {
	input := [][]byte{[]byte("a"), []byte("c"), []byte("e")}
	index, err := New(input, byteOrder)
	if err != nil {
		t.Fatal(err)
	}
	input[0][0] = 'z'
	input[1] = []byte("x")
	var group sync.WaitGroup
	for worker := 0; worker < 16; worker++ {
		group.Add(1)
		go func() {
			defer group.Done()
			for i := 0; i < 100; i++ {
				position, found, err := index.LowerBound([]byte("d"))
				if err != nil || position != 2 || !found {
					t.Errorf("concurrent LowerBound = (%d,%v,%v)", position, found, err)
					return
				}
			}
		}()
	}
	group.Wait()
}

func TestLowerBoundComparatorCallsAreLogarithmic(t *testing.T) {
	keys := make([][]byte, MaxKeys)
	for i := range keys {
		keys[i] = []byte{byte(i >> 8), byte(i)}
	}
	calls := 0
	compare := Comparator(func(left, right []byte) (int, error) {
		calls++
		return bytes.Compare(left, right), nil
	})
	index, err := New(keys, compare)
	if err != nil {
		t.Fatal(err)
	}
	calls = 0
	if _, _, err := index.LowerBound([]byte{0x20, 0x01}); err != nil {
		t.Fatal(err)
	}
	if calls > 18 {
		t.Fatalf("lower-bound comparator calls = %d, want <=18", calls)
	}
}

func TestLevelDBInternalTagNumericOrder(t *testing.T) {
	type internal struct {
		user string
		seq  uint64
		kind byte
	}
	encode := func(value internal) []byte {
		key := append([]byte(value.user), make([]byte, 8)...)
		tag := value.seq<<8 | uint64(value.kind)
		binary.LittleEndian.PutUint64(key[len(value.user):], tag)
		return key
	}
	compare := Comparator(func(left, right []byte) (int, error) {
		if len(left) < 8 || len(right) < 8 {
			return 0, errDecode
		}
		leftUser, rightUser := left[:len(left)-8], right[:len(right)-8]
		if order := bytes.Compare(leftUser, rightUser); order != 0 {
			return order, nil
		}
		leftTag := binary.LittleEndian.Uint64(left[len(left)-8:])
		rightTag := binary.LittleEndian.Uint64(right[len(right)-8:])
		switch {
		case leftTag > rightTag:
			return -1, nil
		case leftTag < rightTag:
			return 1, nil
		default:
			return 0, nil
		}
	})
	keys := [][]byte{
		encode(internal{"user-a", 9, 1}),
		encode(internal{"user-a", 7, 1}),
		encode(internal{"user-a", 2, 0}),
		encode(internal{"user-b", 4, 1}),
	}
	index, err := New(keys, compare)
	if err != nil {
		t.Fatal(err)
	}
	query := encode(internal{"user-a", 6, 1})
	position, found, err := index.LowerBound(query)
	if err != nil || position != 2 || !found {
		t.Fatalf("internal-key lower bound = (%d,%v,%v), want (2,true,nil)", position, found, err)
	}
}

func FuzzLowerBound(F *testing.F) {
	F.Add([]byte{1, 3, 8, 10}, byte(5))
	F.Add([]byte{}, byte(0))
	F.Fuzz(func(t *testing.T, raw []byte, query byte) {
		if len(raw) > 128 {
			t.Skip()
		}
		keys := make([][]byte, 0, len(raw))
		for _, value := range raw {
			keys = append(keys, []byte{value})
		}
		// Input is reduced to sorted unique bytes to satisfy New's contract.
		sort.Slice(keys, func(i, j int) bool { return keys[i][0] < keys[j][0] })
		unique := keys[:0]
		for _, key := range keys {
			if len(unique) == 0 || unique[len(unique)-1][0] != key[0] {
				unique = append(unique, key)
			}
		}
		index, err := New(unique, byteOrder)
		if err != nil {
			t.Fatal(err)
		}
		got, found, err := index.LowerBound([]byte{query})
		want, wantFound, oracleErr := linearLowerBound(unique, []byte{query}, byteOrder)
		if err != nil || oracleErr != nil || got != want || found != wantFound {
			t.Fatalf("lower-bound = (%d,%v,%v), want (%d,%v,%v)", got, found, err, want, wantFound, oracleErr)
		}
	})
}

func linearLowerBound(keys [][]byte, target []byte, compare Comparator) (int, bool, error) {
	for i, key := range keys {
		order, err := compare(key, target)
		if err != nil {
			return 0, false, err
		}
		if order >= 0 {
			return i, true, nil
		}
	}
	return len(keys), false, nil
}
