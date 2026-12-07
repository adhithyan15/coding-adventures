package storagesstblocklowerbound

import (
	"bytes"
	"encoding/binary"
	"errors"
	"sort"
	"testing"

	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
)

func lexical(left, right []byte) (int, error) { return bytes.Compare(left, right), nil }

var (
	errKeyDecode = errors.New("invalid key encoding")
	errLaterKey  = errors.New("later key comparison failed")
)

func checkedBlock(t *testing.T, entries []storagesstrestartblock.Entry, interval int) storagesstrestartblock.Block {
	t.Helper()
	encoded, err := storagesstrestartblock.Encode(entries, interval)
	if err != nil {
		t.Fatal(err)
	}
	block, err := storagesstrestartblock.Open(encoded)
	if err != nil {
		t.Fatal(err)
	}
	return block
}

func TestFindLowerBoundCandidatesAndEmpty(t *testing.T) {
	block := checkedBlock(t, []storagesstrestartblock.Entry{
		{Key: []byte("a"), Value: []byte("one")},
		{Key: []byte("c"), Value: []byte("two")},
		{Key: []byte("f"), Value: []byte("three")},
	}, 2)
	for _, tc := range []struct {
		query string
		key   string
		found bool
	}{{"0", "a", true}, {"a", "a", true}, {"b", "c", true}, {"c", "c", true}, {"zz", "", false}} {
		entry, found, err := LowerBound(block, []byte(tc.query), lexical)
		if err != nil || found != tc.found || (found && string(entry.Key) != tc.key) {
			t.Fatalf("LowerBound(%q) = (%q,%v,%v), want (%q,%v,nil)", tc.query, entry.Key, found, err, tc.key, tc.found)
		}
	}
	empty := checkedBlock(t, nil, 1)
	if entry, found, err := LowerBound(empty, []byte("q"), lexical); err != nil || found || !isZeroEntry(entry) {
		t.Fatalf("empty block Find = (%+v,%v,%v)", entry, found, err)
	}
}

func TestFindReverseComparator(t *testing.T) {
	reverse := func(left, right []byte) (int, error) { return bytes.Compare(right, left), nil }
	block := checkedBlock(t, []storagesstrestartblock.Entry{{Key: []byte("z")}, {Key: []byte("m")}, {Key: []byte("a")}}, 2)
	for _, tc := range []struct {
		query, want string
		found       bool
	}{{"zz", "z", true}, {"n", "m", true}, {"m", "m", true}, {"0", "", false}} {
		entry, found, err := LowerBound(block, []byte(tc.query), reverse)
		if err != nil || found != tc.found || (found && string(entry.Key) != tc.want) {
			t.Fatalf("reverse LowerBound(%q) = (%q,%v,%v)", tc.query, entry.Key, found, err)
		}
	}
}

func TestFindComparatorAndBlockRefusalOrder(t *testing.T) {
	zero := storagesstrestartblock.Block{}
	if entry, found, err := LowerBound(zero, []byte("q"), nil); err != ErrMissingComparator || found || !isZeroEntry(entry) {
		t.Fatalf("nil comparator = (%+v,%v,%v)", entry, found, err)
	}
	if entry, found, err := LowerBound(zero, []byte("q"), lexical); err != ErrUnopenedBlock || found || !isZeroEntry(entry) {
		t.Fatalf("zero block = (%+v,%v,%v)", entry, found, err)
	}
	invalidReflexive := Comparator(func(left, right []byte) (int, error) {
		if bytes.Equal(left, right) {
			return 1, nil
		}
		return bytes.Compare(left, right), nil
	})
	block := checkedBlock(t, []storagesstrestartblock.Entry{{Key: []byte("a")}}, 1)
	if entry, found, err := LowerBound(block, []byte("q"), invalidReflexive); err != ErrInvalidOrder || found || !isZeroEntry(entry) {
		t.Fatalf("invalid query reflexivity = (%+v,%v,%v)", entry, found, err)
	}
	badKeyCompare := Comparator(func(left, right []byte) (int, error) {
		if bytes.Equal(left, []byte("bad")) {
			return 0, errKeyDecode
		}
		return bytes.Compare(left, right), nil
	})
	badSingleton := checkedBlock(t, []storagesstrestartblock.Entry{{Key: []byte("bad")}}, 1)
	if entry, found, err := LowerBound(badSingleton, []byte("q"), badKeyCompare); err != errKeyDecode || found || !isZeroEntry(entry) {
		t.Fatalf("malformed singleton = (%+v,%v,%v)", entry, found, err)
	}
}

func TestFindRejectsNonIncreasingKeys(t *testing.T) {
	for _, entries := range [][]storagesstrestartblock.Entry{
		{{Key: []byte("a")}, {Key: []byte("a")}},
		{{Key: []byte("b")}, {Key: []byte("a")}},
		{{Key: nil}, {Key: []byte{}}},
	} {
		block := checkedBlock(t, entries, 1)
		if entry, found, err := LowerBound(block, []byte("a"), lexical); err != ErrKeyOrder || found || !isZeroEntry(entry) {
			t.Fatalf("unordered block = (%+v,%v,%v)", entry, found, err)
		}
	}
}

func TestFindChecksEntriesAfterCandidate(t *testing.T) {
	block := checkedBlock(t, []storagesstrestartblock.Entry{
		{Key: []byte("a"), Value: []byte("before")},
		{Key: []byte("c"), Value: []byte("candidate")},
		{Key: []byte("z"), Value: []byte("later")},
	}, 1)
	compare := Comparator(func(left, right []byte) (int, error) {
		if bytes.Equal(left, []byte("z")) && bytes.Equal(right, []byte("z")) {
			return 0, errLaterKey
		}
		return bytes.Compare(left, right), nil
	})
	entry, found, err := LowerBound(block, []byte("b"), compare)
	if err != errLaterKey || found || !isZeroEntry(entry) {
		t.Fatalf("latent later error = (%+v,%v,%v)", entry, found, err)
	}
	duplicateAfterCandidate := checkedBlock(t, []storagesstrestartblock.Entry{
		{Key: []byte("a")}, {Key: []byte("c")}, {Key: []byte("c")},
	}, 1)
	entry, found, err = LowerBound(duplicateAfterCandidate, []byte("a"), lexical)
	if err != ErrKeyOrder || found || !isZeroEntry(entry) {
		t.Fatalf("late key-order error = (%+v,%v,%v)", entry, found, err)
	}
}

func TestFindPropagatesComparatorErrorsAndDetachesResults(t *testing.T) {
	block := checkedBlock(t, []storagesstrestartblock.Entry{{Key: []byte("alpha"), Value: []byte("value")}, {Key: []byte("omega")}}, 1)
	compare := Comparator(func(left, right []byte) (int, error) {
		if bytes.Equal(left, []byte("invalid")) || bytes.Equal(right, []byte("invalid")) {
			return 0, errKeyDecode
		}
		return bytes.Compare(left, right), nil
	})
	if entry, found, err := LowerBound(block, []byte("invalid"), compare); err != errKeyDecode || found || !isZeroEntry(entry) {
		t.Fatalf("query error = (%+v,%v,%v)", entry, found, err)
	}
	first, found, err := LowerBound(block, []byte("a"), lexical)
	if err != nil || !found {
		t.Fatalf("first result = (%+v,%v,%v)", first, found, err)
	}
	first.Key[0] = 'x'
	first.Value[0] = 'x'
	again, found, err := LowerBound(block, []byte("a"), lexical)
	if err != nil || !found || !bytes.Equal(again.Key, []byte("alpha")) || !bytes.Equal(again.Value, []byte("value")) {
		t.Fatalf("result mutation escaped: (%+v,%v,%v)", again, found, err)
	}
}

func TestFindBoundedAdmittedBlock(t *testing.T) {
	entries := make([]storagesstrestartblock.Entry, storagesstrestartblock.MaxEntries)
	for i := range entries {
		entries[i] = storagesstrestartblock.Entry{Key: []byte{byte(i >> 8), byte(i)}, Value: []byte{byte(i)}}
	}
	block := checkedBlock(t, entries, 1)
	entry, found, err := LowerBound(block, []byte{0x10, 0}, lexical)
	if err != nil || !found || !bytes.Equal(entry.Key, []byte{0x10, 0}) {
		t.Fatalf("bounded block lower bound = (%x,%v,%v)", entry.Key, found, err)
	}
}

func TestKeyBoundsAscendingDescendingSingletonAndEmpty(t *testing.T) {
	ascending := checkedBlock(t, []storagesstrestartblock.Entry{
		{Key: []byte("a")}, {Key: []byte("c")}, {Key: []byte("z")},
	}, 2)
	bounds, found, err := KeyBounds(ascending, lexical)
	if err != nil || !found || !bytes.Equal(bounds.First, []byte("a")) || !bytes.Equal(bounds.Last, []byte("z")) {
		t.Fatalf("ascending bounds = (%q,%q,%v,%v)", bounds.First, bounds.Last, found, err)
	}

	descending := checkedBlock(t, []storagesstrestartblock.Entry{
		{Key: []byte("z")}, {Key: []byte("m")}, {Key: []byte("a")},
	}, 2)
	bounds, found, err = KeyBounds(descending, func(left, right []byte) (int, error) {
		return bytes.Compare(right, left), nil
	})
	if err != nil || !found || !bytes.Equal(bounds.First, []byte("z")) || !bytes.Equal(bounds.Last, []byte("a")) {
		t.Fatalf("descending bounds = (%q,%q,%v,%v)", bounds.First, bounds.Last, found, err)
	}

	emptyKey := checkedBlock(t, []storagesstrestartblock.Entry{{Key: []byte{}}}, 1)
	bounds, found, err = KeyBounds(emptyKey, lexical)
	if err != nil || !found || len(bounds.First) != 0 || len(bounds.Last) != 0 {
		t.Fatalf("empty-key bounds = (%q,%q,%v,%v)", bounds.First, bounds.Last, found, err)
	}

	singleton := checkedBlock(t, []storagesstrestartblock.Entry{{Key: []byte("only")}}, 1)
	bounds, found, err = KeyBounds(singleton, lexical)
	if err != nil || !found || !bytes.Equal(bounds.First, []byte("only")) || !bytes.Equal(bounds.Last, []byte("only")) {
		t.Fatalf("singleton bounds = (%q,%q,%v,%v)", bounds.First, bounds.Last, found, err)
	}
	bounds.First[0] = 'x'
	if !bytes.Equal(bounds.Last, []byte("only")) {
		t.Fatalf("singleton outputs share storage: first=%q last=%q", bounds.First, bounds.Last)
	}
	again, found, err := KeyBounds(singleton, lexical)
	if err != nil || !found || !bytes.Equal(again.First, []byte("only")) || !bytes.Equal(again.Last, []byte("only")) {
		t.Fatalf("caller mutation escaped: (%q,%q,%v,%v)", again.First, again.Last, found, err)
	}

	empty := checkedBlock(t, nil, 1)
	if bounds, found, err := KeyBounds(empty, lexical); err != nil || found || bounds.First != nil || bounds.Last != nil {
		t.Fatalf("empty block bounds = (%q,%q,%v,%v)", bounds.First, bounds.Last, found, err)
	}
}

func TestKeyBoundsRefusalOrderAndFullValidation(t *testing.T) {
	zero := storagesstrestartblock.Block{}
	if bounds, found, err := KeyBounds(zero, nil); err != ErrMissingComparator || found || !isZeroBounds(bounds) {
		t.Fatalf("nil comparator = (%+v,%v,%v)", bounds, found, err)
	}
	if bounds, found, err := KeyBounds(zero, lexical); err != ErrUnopenedBlock || found || !isZeroBounds(bounds) {
		t.Fatalf("zero block = (%+v,%v,%v)", bounds, found, err)
	}

	badKey := checkedBlock(t, []storagesstrestartblock.Entry{{Key: []byte("a")}, {Key: []byte("bad")}}, 1)
	badCompare := Comparator(func(left, right []byte) (int, error) {
		if bytes.Equal(left, []byte("bad")) {
			return 0, errKeyDecode
		}
		return bytes.Compare(left, right), nil
	})
	if bounds, found, err := KeyBounds(badKey, badCompare); err != errKeyDecode || found || !isZeroBounds(bounds) {
		t.Fatalf("late bad key = (%+v,%v,%v)", bounds, found, err)
	}

	duplicate := checkedBlock(t, []storagesstrestartblock.Entry{{Key: []byte("a")}, {Key: []byte("a")}}, 1)
	if bounds, found, err := KeyBounds(duplicate, lexical); err != ErrKeyOrder || found || !isZeroBounds(bounds) {
		t.Fatalf("duplicate key = (%+v,%v,%v)", bounds, found, err)
	}
}

func TestKeyBoundsUsesTypedInternalKeyOrder(t *testing.T) {
	internal := func(user string, sequence uint64) []byte {
		key := append([]byte(user), make([]byte, 8)...)
		binary.LittleEndian.PutUint64(key[len(user):], sequence)
		return key
	}
	compare := Comparator(func(left, right []byte) (int, error) {
		if len(left) < 8 || len(right) < 8 {
			return 0, errKeyDecode
		}
		leftUser, rightUser := left[:len(left)-8], right[:len(right)-8]
		if order := bytes.Compare(leftUser, rightUser); order != 0 {
			return order, nil
		}
		leftTag := binary.LittleEndian.Uint64(left[len(left)-8:])
		rightTag := binary.LittleEndian.Uint64(right[len(right)-8:])
		if leftTag > rightTag {
			return -1, nil
		}
		if leftTag < rightTag {
			return 1, nil
		}
		return 0, nil
	})
	first, last := internal("a", 9), internal("z", 1)
	block := checkedBlock(t, []storagesstrestartblock.Entry{
		{Key: first}, {Key: internal("a", 2)}, {Key: last},
	}, 1)
	bounds, found, err := KeyBounds(block, compare)
	if err != nil || !found || !bytes.Equal(bounds.First, first) || !bytes.Equal(bounds.Last, last) {
		t.Fatalf("typed internal bounds = (%x,%x,%v,%v)", bounds.First, bounds.Last, found, err)
	}
	malformed := checkedBlock(t, []storagesstrestartblock.Entry{{Key: first}, {Key: []byte("bad")}}, 1)
	if bounds, found, err := KeyBounds(malformed, compare); err != errKeyDecode || found || !isZeroBounds(bounds) {
		t.Fatalf("late malformed internal key = (%+v,%v,%v)", bounds, found, err)
	}
}

func FuzzLowerBound(F *testing.F) {
	F.Add([]byte{1, 4, 8}, byte(5))
	F.Add([]byte{}, byte(0))
	F.Fuzz(func(t *testing.T, raw []byte, target byte) {
		if len(raw) > 96 {
			t.Skip()
		}
		keys := make([][]byte, len(raw))
		for i, value := range raw {
			keys[i] = []byte{value}
		}
		sort.Slice(keys, func(i, j int) bool { return keys[i][0] < keys[j][0] })
		unique := keys[:0]
		for _, key := range keys {
			if len(unique) == 0 || unique[len(unique)-1][0] != key[0] {
				unique = append(unique, key)
			}
		}
		entries := make([]storagesstrestartblock.Entry, len(unique))
		for i, key := range unique {
			entries[i] = storagesstrestartblock.Entry{Key: key, Value: []byte{byte(i)}}
		}
		block := checkedBlock(t, entries, 4)
		got, found, err := LowerBound(block, []byte{target}, lexical)
		want, wantFound := linear(unique, []byte{target})
		if err != nil || found != wantFound || (found && !bytes.Equal(got.Key, want)) {
			t.Fatalf("Find = (%x,%v,%v), want (%x,%v,nil)", got.Key, found, err, want, wantFound)
		}
	})
}

func FuzzKeyBounds(F *testing.F) {
	F.Add([]byte{1, 4, 8})
	F.Add([]byte{})
	F.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 96 {
			t.Skip()
		}
		keys := make([][]byte, len(raw))
		for i, value := range raw {
			keys[i] = []byte{value}
		}
		sort.Slice(keys, func(i, j int) bool { return keys[i][0] < keys[j][0] })
		unique := keys[:0]
		for _, key := range keys {
			if len(unique) == 0 || unique[len(unique)-1][0] != key[0] {
				unique = append(unique, key)
			}
		}
		entries := make([]storagesstrestartblock.Entry, len(unique))
		for i, key := range unique {
			entries[i] = storagesstrestartblock.Entry{Key: key}
		}
		block := checkedBlock(t, entries, 4)
		bounds, found, err := KeyBounds(block, lexical)
		if err != nil || found != (len(unique) != 0) {
			t.Fatalf("KeyBounds found=%v err=%v for %x", found, err, raw)
		}
		if found && (!bytes.Equal(bounds.First, unique[0]) || !bytes.Equal(bounds.Last, unique[len(unique)-1])) {
			t.Fatalf("KeyBounds=(%x,%x), want (%x,%x)", bounds.First, bounds.Last, unique[0], unique[len(unique)-1])
		}
	})
}

func linear(keys [][]byte, target []byte) ([]byte, bool) {
	for _, key := range keys {
		if bytes.Compare(key, target) >= 0 {
			return key, true
		}
	}
	return nil, false
}

func isZeroBounds(bounds Bounds) bool {
	return bounds.First == nil && bounds.Last == nil
}

func isZeroEntry(entry storagesstrestartblock.Entry) bool {
	return entry.Key == nil && entry.Value == nil
}
