package storagesstblocklowerbound

import (
	"bytes"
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

func linear(keys [][]byte, target []byte) ([]byte, bool) {
	for _, key := range keys {
		if bytes.Compare(key, target) >= 0 {
			return key, true
		}
	}
	return nil, false
}

func isZeroEntry(entry storagesstrestartblock.Entry) bool {
	return entry.Key == nil && entry.Value == nil
}
