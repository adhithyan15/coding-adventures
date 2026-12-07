package storageleveldbtablepoint

import (
	"bytes"
	"errors"
	"sort"
	"testing"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
)

var errSource = errors.New("source refused")

type memorySource struct {
	entries []storagesstrestartblock.Entry
	answer  *storagesstrestartblock.Entry
	err     error
	calls   int
	probe   []byte
}

func (source *memorySource) LowerBound(key []byte) (storagesstrestartblock.Entry, bool, error) {
	source.calls++
	source.probe = bytes.Clone(key)
	if source.err != nil {
		return storagesstrestartblock.Entry{}, false, source.err
	}
	if source.answer != nil {
		return *source.answer, true, nil
	}
	for _, entry := range source.entries {
		order, err := storageleveldbinternalkey.Compare(entry.Key, key)
		if err != nil {
			return storagesstrestartblock.Entry{}, false, err
		}
		if order >= 0 {
			return entry, true, nil
		}
	}
	return storagesstrestartblock.Entry{}, false, nil
}

func makeEntry(t *testing.T, userKey []byte, sequence uint64, kind storageleveldbinternalkey.Kind, value []byte) storagesstrestartblock.Entry {
	t.Helper()
	key, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{
		UserKey: userKey, Sequence: sequence, Kind: kind,
	})
	if err != nil {
		t.Fatal(err)
	}
	return storagesstrestartblock.Entry{Key: key, Value: bytes.Clone(value)}
}

func sortedSource(t *testing.T, entries ...storagesstrestartblock.Entry) *memorySource {
	t.Helper()
	sort.Slice(entries, func(i, j int) bool {
		order, err := storageleveldbinternalkey.Compare(entries[i].Key, entries[j].Key)
		if err != nil {
			t.Fatal(err)
		}
		return order < 0
	})
	return &memorySource{entries: entries}
}

func TestLookupSnapshotValueDeletionAndProbeOrder(t *testing.T) {
	source := sortedSource(t,
		makeEntry(t, []byte("k"), 4, storageleveldbinternalkey.Value, []byte("old")),
		makeEntry(t, []byte("k"), 7, storageleveldbinternalkey.Deletion, nil),
		makeEntry(t, []byte("k"), 7, storageleveldbinternalkey.Value, []byte("same-sequence value")),
		makeEntry(t, []byte("k"), 9, storageleveldbinternalkey.Value, []byte("future")),
		makeEntry(t, []byte("next"), 1, storageleveldbinternalkey.Value, []byte("next")),
	)
	got, err := Lookup(source, []byte("k"), 7)
	if err != nil || got.Kind != Value || got.Sequence != 7 || string(got.Value) != "same-sequence value" {
		t.Fatalf("same-sequence value lookup = %+v, %v", got, err)
	}
	wantProbe, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{
		UserKey: []byte("k"), Sequence: 7, Kind: storageleveldbinternalkey.Value,
	})
	if err != nil {
		t.Fatal(err)
	}
	if source.calls != 1 || !bytes.Equal(source.probe, wantProbe) {
		t.Fatalf("source calls=%d probe=%x, want one call with %x", source.calls, source.probe, wantProbe)
	}

	deletedSource := sortedSource(t, makeEntry(t, []byte("k"), 7, storageleveldbinternalkey.Deletion, nil))
	got, err = Lookup(deletedSource, []byte("k"), 7)
	if err != nil || got.Kind != Deleted || got.Sequence != 7 || got.Value != nil {
		t.Fatalf("same-sequence deletion lookup = %+v, %v", got, err)
	}

	oldSource := sortedSource(t,
		makeEntry(t, []byte("k"), 4, storageleveldbinternalkey.Value, []byte("old")),
		makeEntry(t, []byte("k"), 9, storageleveldbinternalkey.Value, []byte("new")),
	)
	got, err = Lookup(oldSource, []byte("k"), 5)
	if err != nil || got.Kind != Value || got.Sequence != 4 || string(got.Value) != "old" {
		t.Fatalf("older visible value = %+v, %v", got, err)
	}
}

func TestLookupMissingEmptyBinaryAndDetachedValue(t *testing.T) {
	emptyKey := []byte{}
	emptyValue := []byte{}
	source := sortedSource(t,
		makeEntry(t, emptyKey, 3, storageleveldbinternalkey.Value, emptyValue),
		makeEntry(t, []byte{0, 0xff}, 2, storageleveldbinternalkey.Value, []byte("binary")),
	)
	got, err := Lookup(source, emptyKey, 3)
	if err != nil || got.Kind != Value || got.Sequence != 3 || len(got.Value) != 0 {
		t.Fatalf("empty key/value = %+v, %v", got, err)
	}
	if got.Value != nil {
		got.Value = append(got.Value, 1)
	}
	if !bytes.Equal(source.entries[0].Value, emptyValue) {
		t.Fatalf("empty result mutated source value: %x", source.entries[0].Value)
	}

	missing, err := Lookup(source, []byte{0, 0xfe}, 3)
	if err != nil || !zeroResult(missing) || source.calls != 2 {
		t.Fatalf("different next key = %+v, %v, calls=%d", missing, err, source.calls)
	}

	value := []byte("borrowed")
	entry := makeEntry(t, []byte("x"), 2, storageleveldbinternalkey.Value, value)
	detachedSource := &memorySource{answer: &entry}
	detached, err := Lookup(detachedSource, []byte("x"), 2)
	if err != nil || detached.Kind != Value || !bytes.Equal(detached.Value, value) {
		t.Fatalf("detached lookup = %+v, %v", detached, err)
	}
	entry.Value[0] ^= 0xff
	if bytes.Equal(detached.Value, entry.Value) {
		t.Fatalf("result aliases source value: result=%q source=%q", detached.Value, entry.Value)
	}
}

func TestLookupRefusalPrecedenceAndAtomicResults(t *testing.T) {
	if got, err := Lookup(nil, []byte("k"), 0); !zeroResult(got) || err != ErrNilSource {
		t.Fatalf("nil source = %+v, %v", got, err)
	}
	invalid := &memorySource{}
	if got, err := Lookup(invalid, []byte("k"), storageleveldbinternalkey.MaxSequence+1); !zeroResult(got) || err != storageleveldbinternalkey.ErrSequence || invalid.calls != 0 {
		t.Fatalf("invalid sequence = %+v, %v, calls=%d", got, err, invalid.calls)
	}
	refusing := &memorySource{err: errSource}
	if got, err := Lookup(refusing, []byte("k"), 3); !zeroResult(got) || err != errSource || refusing.calls != 1 {
		t.Fatalf("source refusal = %+v, %v, calls=%d", got, err, refusing.calls)
	}
	if got, err := Lookup(&memorySource{}, []byte("k"), 3); !zeroResult(got) || err != nil {
		t.Fatalf("absent key = %+v, %v", got, err)
	}

	malformed := &memorySource{answer: &storagesstrestartblock.Entry{Key: []byte("short")}}
	if got, err := Lookup(malformed, []byte("k"), 3); !zeroResult(got) || err != storageleveldbinternalkey.ErrTruncated {
		t.Fatalf("malformed answer = %+v, %v", got, err)
	}
	beforeProbe := makeEntry(t, []byte("k"), 4, storageleveldbinternalkey.Value, []byte("future"))
	inconsistent := &memorySource{answer: &beforeProbe}
	if got, err := Lookup(inconsistent, []byte("k"), 3); !zeroResult(got) || err != ErrEntryBeforeProbe {
		t.Fatalf("inconsistent answer = %+v, %v", got, err)
	}
}

func FuzzLookupSnapshot(f *testing.F) {
	f.Add([]byte("key"), uint64(3))
	f.Add([]byte{}, uint64(0))
	f.Add([]byte{0, 0xff}, storageleveldbinternalkey.MaxSequence)
	f.Fuzz(func(t *testing.T, userKey []byte, snapshot uint64) {
		if len(userKey) > 128 || snapshot > storageleveldbinternalkey.MaxSequence {
			return
		}
		keys := [][]byte{nil, []byte("key"), append(bytes.Clone(userKey), 0), []byte{0, 0xff}}
		entries := make([]storagesstrestartblock.Entry, 0, len(keys)*4)
		sequences := []uint64{0, 1, snapshot}
		for _, candidateKey := range keys {
			for _, sequence := range sequences {
				entries = append(entries,
					makeEntry(t, candidateKey, sequence, storageleveldbinternalkey.Deletion, nil),
					makeEntry(t, candidateKey, sequence, storageleveldbinternalkey.Value, []byte{byte(sequence)}),
				)
			}
		}
		source := sortedSource(t, entries...)
		got, err := Lookup(source, userKey, snapshot)
		if err != nil {
			t.Fatalf("Lookup: %v", err)
		}
		probe, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{
			UserKey: userKey, Sequence: snapshot, Kind: storageleveldbinternalkey.Value,
		})
		if err != nil {
			t.Fatal(err)
		}
		var want Result
		for _, entry := range source.entries {
			order, err := storageleveldbinternalkey.Compare(entry.Key, probe)
			if err != nil {
				t.Fatal(err)
			}
			if order < 0 {
				continue
			}
			parsed, err := storageleveldbinternalkey.Parse(entry.Key)
			if err != nil {
				t.Fatal(err)
			}
			if !bytes.Equal(parsed.UserKey, userKey) {
				break
			}
			if parsed.Kind == storageleveldbinternalkey.Deletion {
				want = Result{Kind: Deleted, Sequence: parsed.Sequence}
			} else {
				want = Result{Kind: Value, Sequence: parsed.Sequence, Value: bytes.Clone(entry.Value)}
			}
			break
		}
		if got.Kind != want.Kind || got.Sequence != want.Sequence || !bytes.Equal(got.Value, want.Value) {
			t.Fatalf("Lookup(%x,%d)=%+v, want %+v (probe=%x)", userKey, snapshot, got, want, probe)
		}
	})
}

func zeroResult(result Result) bool {
	return result.Kind == Missing && result.Sequence == 0 && result.Value == nil
}
