package storageleveldbrecoveredpoint

import (
	"bytes"
	"errors"
	"reflect"
	"sync"
	"testing"

	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbfileversion "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-version"
	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldblevelfiles "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-level-files"
	storageleveldbpointselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-point-file-selection"
	storageleveldbtablepoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbversionpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-point"
	storageleveldbversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-recovery"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	storageleveldbwalpoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-point"
	lsminternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

func makeWALRun(number uint64, key []byte, value []byte, sequence uint64, deleted bool) storageleveldbwalcatalogrecovery.Run {
	table := storagelsmversionedmemtable.New()
	if deleted {
		if err := table.Delete(key, sequence); err != nil {
			panic(err)
		}
	} else if err := table.Put(key, value, sequence); err != nil {
		panic(err)
	}
	return storageleveldbwalcatalogrecovery.Run{
		Log:  storageleveldbwalcatalog.Log{Number: number, Name: "unused.log"},
		File: storageleveldbwalfilerecovery.Recovered{Run: table.Freeze()},
	}
}

type operation struct {
	key      []byte
	value    []byte
	sequence uint64
	kind     uint8
}

func makeWALRunOperations(number uint64, operations ...operation) storageleveldbwalcatalogrecovery.Run {
	table := storagelsmversionedmemtable.New()
	for _, item := range operations {
		if item.kind == uint8(internalkey.Deletion) {
			if err := table.Delete(item.key, item.sequence); err != nil {
				panic(err)
			}
		} else if err := table.Put(item.key, item.value, item.sequence); err != nil {
			panic(err)
		}
	}
	return storageleveldbwalcatalogrecovery.Run{
		Log:  storageleveldbwalcatalog.Log{Number: number, Name: "unused.log"},
		File: storageleveldbwalfilerecovery.Recovered{Run: table.Freeze()},
	}
}

func configuredVersion(t *testing.T, numbers ...uint64) storageleveldbfileversion.Version {
	t.Helper()
	smallest, err := internalkey.Encode(internalkey.Key{UserKey: nil, Sequence: internalkey.MaxSequence, Kind: internalkey.Value})
	if err != nil {
		t.Fatal(err)
	}
	largest, err := internalkey.Encode(internalkey.Key{UserKey: []byte{0xff, 0xff, 0xff}, Kind: internalkey.Deletion})
	if err != nil {
		t.Fatal(err)
	}
	files := make([]storageleveldbfilerange.File, 0, len(numbers))
	for _, number := range numbers {
		file, err := storageleveldbfilerange.New(storageleveldbversionedit.NewFile{
			Level: 0, Number: number, FileSize: 64, Smallest: smallest, Largest: largest,
		})
		if err != nil {
			t.Fatal(err)
		}
		files = append(files, file)
	}
	list, err := storageleveldblevelfiles.New(0, files)
	if err != nil {
		t.Fatal(err)
	}
	version, err := storageleveldbfileversion.New([]storageleveldblevelfiles.List{list})
	if err != nil {
		t.Fatal(err)
	}
	return version
}

func recovered(version storageleveldbfileversion.Version, runs ...storageleveldbwalcatalogrecovery.Run) storageleveldbdirectoryrecovery.Recovered {
	return storageleveldbdirectoryrecovery.Recovered{
		Manifest: storageleveldbheldversionrecovery.Recovered{
			Snapshot: storageleveldbversionrecovery.Snapshot{Files: version},
		},
		WAL: storageleveldbwalcatalogrecovery.Recovered{Runs: runs},
	}
}

func TestLookupWALValueAndDeletionShortCircuitTable(t *testing.T) {
	version := configuredVersion(t, 10)
	for _, test := range []struct {
		name     string
		key      string
		value    []byte
		sequence uint64
		deleted  bool
		want     storageleveldbtablepoint.Result
	}{
		{
			name: "empty value is a hit", key: "empty", sequence: 0,
			want: storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Value: []byte{}},
		},
		{
			name: "deletion masks table value", key: "deleted", sequence: 9, deleted: true,
			want: storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Deleted, Sequence: 9},
		},
	} {
		t.Run(test.name, func(t *testing.T) {
			wal := makeWALRun(17, []byte(test.key), test.value, test.sequence, test.deleted)
			callCount := 0
			got, err := Lookup(recovered(version, wal), func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
				callCount++
				return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: 1, Value: []byte("table")}, nil
			}, []byte(test.key), test.sequence)
			if err != nil || got.Point.Kind != test.want.Kind || got.Point.Sequence != test.want.Sequence || !bytes.Equal(got.Point.Value, test.want.Value) || got.Source != SourceWAL || got.FileNumber != 17 {
				t.Fatalf("Lookup = %+v, %v; want %+v from WAL 17", got, err, test.want)
			}
			if callCount != 0 {
				t.Fatalf("table callback called %d times after WAL hit", callCount)
			}
		})
	}
}

func TestLookupWithActiveFoldsOlderAndActiveCandidates(t *testing.T) {
	version := configuredVersion(t, 10)
	older := makeWALRun(7, []byte("k"), []byte("older"), 9, false)
	active := storageleveldbwalpoint.Result{Point: storagelsmversionedmemtable.ReadResult{Kind: storagelsmversionedmemtable.ReadValue, Sequence: 5, Value: []byte("active")}, LogNumber: 20}
	called := false
	got, err := LookupWithActive(recovered(version, older), func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
		called = true
		return storageleveldbtablepoint.Result{}, nil
	}, []byte("k"), 12, active)
	if err != nil || got.Source != SourceWAL || got.FileNumber != 7 || got.Point.Sequence != 9 || string(got.Point.Value) != "older" || called {
		t.Fatalf("older WAL winner=%+v err=%v table=%v", got, err, called)
	}
	older = makeWALRun(7, []byte("k"), nil, 5, true)
	active.Point = storagelsmversionedmemtable.ReadResult{Kind: storagelsmversionedmemtable.ReadValue, Sequence: 5, Value: []byte("active")}
	got, err = LookupWithActive(recovered(version, older), func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
		t.Fatal("table callback after active hit")
		return storageleveldbtablepoint.Result{}, nil
	}, []byte("k"), 12, active)
	if err != nil || got.Source != SourceWAL || got.FileNumber != 20 || got.Point.Kind != storageleveldbtablepoint.Value {
		t.Fatalf("active tied winner=%+v err=%v", got, err)
	}
}

func TestLookupWithActiveTombstoneSuppressesTableAndFreezesSnapshot(t *testing.T) {
	version := configuredVersion(t, 10)
	active := storageleveldbwalpoint.Result{Point: storagelsmversionedmemtable.ReadResult{Kind: storagelsmversionedmemtable.ReadDeleted, Sequence: 20}, LogNumber: 30}
	calls := 0
	got, err := LookupWithActive(recovered(version), func(_ storageleveldbfilerange.Metadata, _ []byte, snapshot uint64) (storageleveldbtablepoint.Result, error) {
		calls++
		if snapshot != 17 {
			t.Fatalf("snapshot=%d", snapshot)
		}
		return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: snapshot}, nil
	}, []byte("k"), 17, active)
	if err != nil || got.Source != SourceWAL || got.Point.Kind != storageleveldbtablepoint.Deleted || calls != 0 {
		t.Fatalf("active tombstone=%+v err=%v calls=%d", got, err, calls)
	}
	missing := storageleveldbwalpoint.Result{}
	got, err = LookupWithActive(recovered(version), func(_ storageleveldbfilerange.Metadata, _ []byte, snapshot uint64) (storageleveldbtablepoint.Result, error) {
		calls++
		if snapshot != 17 {
			t.Fatalf("snapshot=%d", snapshot)
		}
		return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: snapshot, Value: []byte("table")}, nil
	}, []byte("k"), 17, missing)
	if err != nil || got.Source != SourceTable || got.Point.Sequence != 17 || calls == 0 {
		t.Fatalf("table fallback=%+v err=%v calls=%d", got, err, calls)
	}
}

func TestLookupWithActiveRejectsUnqualifiedCandidateBeforeTable(t *testing.T) {
	version := configuredVersion(t, 10)
	for _, active := range []storageleveldbwalpoint.Result{
		{Point: storagelsmversionedmemtable.ReadResult{Kind: storagelsmversionedmemtable.ReadValue, Sequence: 1}},
		{Point: storagelsmversionedmemtable.ReadResult{Kind: storagelsmversionedmemtable.ReadDeleted, Sequence: 1}},
		{Point: storagelsmversionedmemtable.ReadResult{Kind: storagelsmversionedmemtable.ReadKind(99)}, LogNumber: 1},
	} {
		calls := 0
		got, err := LookupWithActive(recovered(version), func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
			calls++
			return storageleveldbtablepoint.Result{}, nil
		}, []byte("k"), 5, active)
		if !errors.Is(err, ErrInvalidActive) || !reflect.DeepEqual(got, Result{}) || calls != 0 {
			t.Fatalf("active=%+v got=%+v err=%v calls=%d", active, got, err, calls)
		}
	}
}

func TestLookupFallsBackToTableOnlyAfterCompleteWALMiss(t *testing.T) {
	version := configuredVersion(t, 11, 12)
	runs := []storageleveldbwalcatalogrecovery.Run{
		makeWALRun(5, []byte("stale"), []byte("old"), 2, false),
		makeWALRun(8, []byte("other"), []byte("irrelevant"), 3, false),
	}
	var visited []uint64
	read := func(file storageleveldbfilerange.Metadata, _ []byte, snapshot uint64) (storageleveldbtablepoint.Result, error) {
		visited = append(visited, file.Number)
		if file.Number == 11 {
			return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: snapshot, Value: []byte("from table")}, nil
		}
		return storageleveldbtablepoint.Result{}, nil
	}
	got, err := Lookup(recovered(version, runs...), read, []byte("key"), 4)
	if err != nil || got.Point.Kind != storageleveldbtablepoint.Value || got.Point.Sequence != 4 || string(got.Point.Value) != "from table" || got.Source != SourceTable || got.FileNumber != 11 {
		t.Fatalf("table fallback = %+v, %v", got, err)
	}
	if !reflect.DeepEqual(visited, []uint64{12, 11}) {
		t.Fatalf("table visit order = %v, want LevelDB candidate order [12 11]", visited)
	}
}

func TestLookupZeroFileNumberTableHitUsesPointKind(t *testing.T) {
	version := configuredVersion(t, 0)
	got, err := Lookup(recovered(version), func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
		return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: 0, Value: []byte("zero number")}, nil
	}, []byte("zero"), 0)
	if err != nil || got.Source != SourceTable || got.FileNumber != 0 || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "zero number" {
		t.Fatalf("zero-number table hit = %+v, %v", got, err)
	}
	miss, err := Lookup(recovered(configuredVersion(t)), func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
		return storageleveldbtablepoint.Result{}, nil
	}, []byte("missing"), 0)
	if err != nil || !reflect.DeepEqual(miss, Result{}) {
		t.Fatalf("zero-number miss = %+v, %v", miss, err)
	}
}

func TestLookupPreflightErrorsBeforeWALOrTableEffects(t *testing.T) {
	var tableCalls int
	read := func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
		tableCalls++
		return storageleveldbtablepoint.Result{}, nil
	}
	unconfigured := storageleveldbdirectoryrecovery.Recovered{
		WAL: storageleveldbwalcatalogrecovery.Recovered{Runs: []storageleveldbwalcatalogrecovery.Run{
			makeWALRun(0, []byte("k"), []byte("v"), 1, false),
		}},
	}
	if got, err := Lookup(unconfigured, read, []byte("k"), 1); !reflect.DeepEqual(got, Result{}) || err != storageleveldbpointselection.ErrUnconfiguredVersion {
		t.Fatalf("unconfigured version = %+v, %v; want lower configuration refusal", got, err)
	}
	if got, err := Lookup(unconfigured, nil, []byte("k"), 1); !reflect.DeepEqual(got, Result{}) || err != storageleveldbversionpoint.ErrNilReadTable {
		t.Fatalf("nil callback before unconfigured version = %+v, %v", got, err)
	}
	if tableCalls != 0 {
		t.Fatalf("preflight invoked table callback %d times", tableCalls)
	}

	version := configuredVersion(t)
	invalidOrder := recovered(version, makeWALRun(3, nil, nil, 0, true), makeWALRun(2, nil, nil, 0, true))
	if got, err := Lookup(invalidOrder, read, []byte("k"), 1); !reflect.DeepEqual(got, Result{}) || err != storageleveldbwalpoint.ErrInvalidLogOrder {
		t.Fatalf("WAL order refusal = %+v, %v", got, err)
	}
	if tableCalls != 0 {
		t.Fatalf("invalid WAL order invoked table callback %d times", tableCalls)
	}
}

func TestLookupPreservesFirstLowerErrorAndReturnsZero(t *testing.T) {
	version := configuredVersion(t, 1)
	wal := makeWALRun(4, []byte("other"), []byte("value"), 1, false)
	errWant := errors.New("table device fault")
	got, err := Lookup(recovered(version, wal), func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
		return storageleveldbtablepoint.Result{}, errWant
	}, []byte("key"), 1)
	if !reflect.DeepEqual(got, Result{}) || err != errWant {
		t.Fatalf("table refusal = %+v, %v; want zero and exact lower error", got, err)
	}
	got, err = Lookup(recovered(version), func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
		t.Fatal("table callback ran after WAL rejected invalid key")
		return storageleveldbtablepoint.Result{}, nil
	}, []byte("valid"), internalkey.MaxSequence+1)
	if !reflect.DeepEqual(got, Result{}) || err != lsminternalkey.ErrSequenceOverflow {
		t.Fatalf("invalid query = %+v, %v; want exact internal-key sequence refusal", got, err)
	}
}

func TestLookupMaxSnapshotAndDetachedValues(t *testing.T) {
	version := configuredVersion(t)
	maxKey := []byte{0, 0xff, 0x80}
	input := []byte{0, 1, 0xff}
	wal := makeWALRun(19, maxKey, input, internalkey.MaxSequence, false)
	input[0] = 0xee // The frozen run owns the input value.
	read := func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
		return storageleveldbtablepoint.Result{}, nil
	}
	got, err := Lookup(recovered(version, wal), read, maxKey, internalkey.MaxSequence)
	if err != nil || got.Point.Kind != storageleveldbtablepoint.Value || got.Point.Sequence != internalkey.MaxSequence || got.Source != SourceWAL || got.FileNumber != 19 || !bytes.Equal(got.Point.Value, []byte{0, 1, 0xff}) {
		t.Fatalf("maximum snapshot WAL point = %+v, %v", got, err)
	}
	got.Point.Value[0] = 0xaa
	again, err := Lookup(recovered(version, wal), read, maxKey, internalkey.MaxSequence)
	if err != nil || !bytes.Equal(again.Point.Value, []byte{0, 1, 0xff}) {
		t.Fatalf("WAL result aliased frozen run: %+v, %v", again, err)
	}
}

func TestLookupConcurrentAgainstImmutableRecoveredState(t *testing.T) {
	version := configuredVersion(t, 1)
	wal := makeWALRun(21, []byte("k"), []byte("value"), 7, false)
	state := recovered(version, wal)
	read := func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
		return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: 1, Value: []byte("table")}, nil
	}
	var workers sync.WaitGroup
	workers.Add(8)
	for range 8 {
		go func() {
			defer workers.Done()
			for range 150 {
				got, err := Lookup(state, read, []byte("k"), 7)
				if err != nil || got.Source != SourceWAL || got.FileNumber != 21 || got.Point.Kind != storageleveldbtablepoint.Value || !bytes.Equal(got.Point.Value, []byte("value")) {
					t.Errorf("concurrent lookup = %+v, %v", got, err)
					return
				}
			}
		}()
	}
	workers.Wait()
}

type walModelRevision struct {
	user     []byte
	value    []byte
	sequence uint64
	deleted  bool
	log      uint64
}

func FuzzLookupMatchesFoldedWALAndTableFallback(f *testing.F) {
	f.Add([]byte{0, 1, 2, 'k', 1, 1, 1, 0xaa, 2, 3, 0, 'k', 3, 4, 1, 0xff})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 128 {
			input = input[:128]
		}
		keys := [][]byte{nil, {0}, {'k'}, {'k', 0}, {0xff}, []byte("table")}
		operations := make([][]operation, 4)
		model := make([]walModelRevision, 0)
		for offset := 0; offset+3 < len(input); offset += 4 {
			logIndex := int(input[offset]) % len(operations)
			user := keys[int(input[offset+1])%len(keys)]
			sequence := uint64(input[offset+2] % 8)
			deleted := input[offset+3]&1 == 0
			value := []byte{input[offset], input[offset+1], input[offset+3]}
			item := operation{key: user, value: value, sequence: sequence}
			if deleted {
				item.kind = uint8(internalkey.Deletion)
			} else {
				item.kind = uint8(internalkey.Value)
			}
			operations[logIndex] = append(operations[logIndex], item)
			model = replaceWALModel(model, user, value, sequence, deleted, uint64(10+logIndex))
		}
		runs := make([]storageleveldbwalcatalogrecovery.Run, len(operations))
		for index := range runs {
			runs[index] = makeWALRunOperations(uint64(10+index), operations[index]...)
		}
		version := configuredVersion(t, 5)
		state := recovered(version, runs...)
		read := func(_ storageleveldbfilerange.Metadata, user []byte, snapshot uint64) (storageleveldbtablepoint.Result, error) {
			if bytes.Equal(user, []byte("table")) {
				return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: snapshot, Value: []byte("fallback")}, nil
			}
			return storageleveldbtablepoint.Result{}, nil
		}
		for _, user := range keys {
			for _, snapshot := range []uint64{0, 3, 7, internalkey.MaxSequence} {
				want := modelWALLookup(model, user, snapshot)
				if want.Source == SourceNone && bytes.Equal(user, []byte("table")) {
					want = Result{Point: storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: snapshot, Value: []byte("fallback")}, Source: SourceTable, FileNumber: 5}
				}
				got, err := Lookup(state, read, user, snapshot)
				if err != nil || got.Point.Kind != want.Point.Kind || got.Point.Sequence != want.Point.Sequence || got.Source != want.Source || got.FileNumber != want.FileNumber || !bytes.Equal(got.Point.Value, want.Point.Value) {
					t.Fatalf("key=%x snapshot=%d got=%+v err=%v want=%+v", user, snapshot, got, err, want)
				}
			}
		}
	})
}

func replaceWALModel(revisions []walModelRevision, user, value []byte, sequence uint64, deleted bool, log uint64) []walModelRevision {
	for index := range revisions {
		previous := &revisions[index]
		if bytes.Equal(previous.user, user) && previous.sequence == sequence && previous.deleted == deleted {
			if log >= previous.log {
				revisions[index] = walModelRevision{user: bytes.Clone(user), value: bytes.Clone(value), sequence: sequence, deleted: deleted, log: log}
			}
			return revisions
		}
	}
	return append(revisions, walModelRevision{user: bytes.Clone(user), value: bytes.Clone(value), sequence: sequence, deleted: deleted, log: log})
}

func modelWALLookup(revisions []walModelRevision, user []byte, snapshot uint64) Result {
	var result Result
	for _, candidate := range revisions {
		if !bytes.Equal(candidate.user, user) || candidate.sequence > snapshot {
			continue
		}
		kind := storageleveldbtablepoint.Value
		if candidate.deleted {
			kind = storageleveldbtablepoint.Deleted
		}
		if result.Point.Kind == storageleveldbtablepoint.Missing || candidate.sequence > result.Point.Sequence ||
			(candidate.sequence == result.Point.Sequence && kind == storageleveldbtablepoint.Value && result.Point.Kind == storageleveldbtablepoint.Deleted) ||
			(candidate.sequence == result.Point.Sequence && kind == result.Point.Kind && candidate.log > result.FileNumber) {
			result = Result{Point: storageleveldbtablepoint.Result{Kind: kind, Sequence: candidate.sequence}, Source: SourceWAL, FileNumber: candidate.log}
			if kind == storageleveldbtablepoint.Value {
				result.Point.Value = bytes.Clone(candidate.value)
			}
		}
	}
	return result
}
