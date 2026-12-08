package storageleveldbwalpoint

import (
	"bytes"
	"errors"
	"math/rand"
	"reflect"
	"sync"
	"testing"

	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

type operation struct {
	key      []byte
	value    []byte
	sequence uint64
	kind     uint8
}

type revision struct {
	key      []byte
	value    []byte
	sequence uint64
	kind     uint8
	log      uint64
}

func TestChooseValueDeletionSequenceAndLogTies(t *testing.T) {
	valueBytes := []byte("winner")
	value := Result{Point: storagelsmversionedmemtable.ReadResult{Kind: storagelsmversionedmemtable.ReadValue, Sequence: 5, Value: valueBytes}, LogNumber: 12}
	deleted := Result{Point: storagelsmversionedmemtable.ReadResult{Kind: storagelsmversionedmemtable.ReadDeleted, Sequence: 5}, LogNumber: 20}
	cases := []struct {
		name              string
		left, right, want Result
	}{
		{"missing-left", Result{}, value, value},
		{"missing-right", value, Result{}, value},
		{"higher-sequence", deleted, Result{Point: storagelsmversionedmemtable.ReadResult{Kind: storagelsmversionedmemtable.ReadDeleted, Sequence: 6}, LogNumber: 1}, Result{Point: storagelsmversionedmemtable.ReadResult{Kind: storagelsmversionedmemtable.ReadDeleted, Sequence: 6}, LogNumber: 1}},
		{"value-over-deletion", deleted, value, value},
		{"same-kind-higher-log", Result{Point: value.Point, LogNumber: 12}, Result{Point: value.Point, LogNumber: 13}, Result{Point: value.Point, LogNumber: 13}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got := Choose(tc.left, tc.right)
			if got.Point.Kind != tc.want.Point.Kind || got.Point.Sequence != tc.want.Point.Sequence || got.LogNumber != tc.want.LogNumber || !bytes.Equal(got.Point.Value, tc.want.Point.Value) {
				t.Fatalf("Choose=%+v want=%+v", got, tc.want)
			}
		})
	}
	got := Choose(value, Result{Point: value.Point, LogNumber: 12})
	if &got.Point.Value[0] != &valueBytes[0] {
		t.Fatal("Choose allocated or copied selected value")
	}
}

func TestChooseTwoMissingCandidatesReturnsExactZero(t *testing.T) {
	left := Result{Point: storagelsmversionedmemtable.ReadResult{Kind: storagelsmversionedmemtable.ReadMissing, Value: []byte("ignored")}, LogNumber: 41}
	right := Result{Point: storagelsmversionedmemtable.ReadResult{Kind: storagelsmversionedmemtable.ReadMissing, Sequence: 99}, LogNumber: 42}
	if got := Choose(left, right); !reflect.DeepEqual(got, Result{}) {
		t.Fatalf("Choose(missing, missing)=%+v, want exact zero", got)
	}
}

func makeRun(number uint64, operations ...operation) storageleveldbwalcatalogrecovery.Run {
	table := storagelsmversionedmemtable.New()
	for _, item := range operations {
		if item.kind == uint8(internalkey.KindDeletion) {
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

func TestLookupFoldsRunsBySequenceKindAndLog(t *testing.T) {
	runs := []storageleveldbwalcatalogrecovery.Run{
		makeRun(3,
			operation{key: []byte("same"), value: []byte("old"), sequence: 6, kind: 1},
			operation{key: []byte("later-delete"), value: []byte("old"), sequence: 2, kind: 1},
			operation{key: []byte("same-log-replace"), value: []byte("first"), sequence: 4, kind: 1},
			operation{key: []byte("same-log-replace"), value: []byte("last"), sequence: 4, kind: 1},
		),
		makeRun(8,
			operation{key: []byte("same"), sequence: 6, kind: 0},
			operation{key: []byte("later-delete"), sequence: 9, kind: 0},
			operation{key: []byte("same-sequence"), sequence: 5, kind: 0},
		),
		makeRun(12,
			operation{key: []byte("same"), value: []byte("newest value"), sequence: 6, kind: 1},
			operation{key: []byte("same-sequence"), value: []byte("value wins"), sequence: 5, kind: 1},
			operation{key: []byte("empty"), value: []byte{}, sequence: internalkey.MaxSequence, kind: 1},
			operation{key: []byte("sparse"), value: []byte{0, 0xff}, sequence: 0, kind: 1},
		),
		makeRun(15, operation{key: []byte("same-sequence"), sequence: 5, kind: 0}),
	}
	for _, test := range []struct {
		key      string
		snapshot uint64
		kind     storagelsmversionedmemtable.ReadKind
		sequence uint64
		log      uint64
		value    []byte
	}{
		{key: "same", snapshot: 6, kind: storagelsmversionedmemtable.ReadValue, sequence: 6, log: 12, value: []byte("newest value")},
		{key: "same", snapshot: 5, kind: storagelsmversionedmemtable.ReadMissing},
		{key: "later-delete", snapshot: 9, kind: storagelsmversionedmemtable.ReadDeleted, sequence: 9, log: 8},
		{key: "same-sequence", snapshot: 5, kind: storagelsmversionedmemtable.ReadValue, sequence: 5, log: 12, value: []byte("value wins")},
		{key: "same-log-replace", snapshot: internalkey.MaxSequence, kind: storagelsmversionedmemtable.ReadValue, sequence: 4, log: 3, value: []byte("last")},
		{key: "empty", snapshot: internalkey.MaxSequence, kind: storagelsmversionedmemtable.ReadValue, sequence: internalkey.MaxSequence, log: 12, value: []byte{}},
		{key: "sparse", snapshot: 0, kind: storagelsmversionedmemtable.ReadValue, sequence: 0, log: 12, value: []byte{0, 0xff}},
		{key: "missing", snapshot: internalkey.MaxSequence, kind: storagelsmversionedmemtable.ReadMissing},
	} {
		t.Run(test.key, func(t *testing.T) {
			got, err := Lookup(runs, []byte(test.key), test.snapshot)
			if err != nil || got.Point.Kind != test.kind || got.Point.Sequence != test.sequence || got.LogNumber != test.log || !bytes.Equal(got.Point.Value, test.value) {
				t.Fatalf("Lookup(%q,%d) = %+v, %v; want kind=%d seq=%d log=%d value=%x", test.key, test.snapshot, got, err, test.kind, test.sequence, test.log, test.value)
			}
			if test.kind != storagelsmversionedmemtable.ReadValue && got.Point.Value != nil {
				t.Fatalf("non-value result has payload %x", got.Point.Value)
			}
		})
	}
}

func TestLookupValidatesOrderBeforeKeyAndSnapshot(t *testing.T) {
	badRuns := []storageleveldbwalcatalogrecovery.Run{makeRun(9), makeRun(9)}
	got, err := Lookup(badRuns, make([]byte, internalkey.MaxEncodedKeyBytes), internalkey.MaxSequence+1)
	if !errors.Is(err, ErrInvalidLogOrder) || !reflect.DeepEqual(got, Result{}) {
		t.Fatalf("invalid order before invalid query = %+v, %v", got, err)
	}
	for _, runs := range [][]storageleveldbwalcatalogrecovery.Run{nil, {makeRun(1)}} {
		if result, err := Lookup(runs, []byte("ok"), internalkey.MaxSequence+1); !errors.Is(err, internalkey.ErrSequenceOverflow) || !reflect.DeepEqual(result, Result{}) {
			t.Errorf("invalid snapshot runs=%d = %+v, %v", len(runs), result, err)
		}
		if result, err := Lookup(runs, make([]byte, internalkey.MaxEncodedKeyBytes), 0); !errors.Is(err, internalkey.ErrEncodedKeyTooLarge) || !reflect.DeepEqual(result, Result{}) {
			t.Errorf("invalid key runs=%d = %+v, %v", len(runs), result, err)
		}
	}
	if result, err := Lookup([]storageleveldbwalcatalogrecovery.Run{makeRun(0)}, []byte("ok"), 0); !errors.Is(err, ErrInvalidLogOrder) || !reflect.DeepEqual(result, Result{}) {
		t.Errorf("zero log = %+v, %v", result, err)
	}
}

func TestLookupReturnedValuesAreDetached(t *testing.T) {
	value := []byte{0, 1, 0xff}
	runs := []storageleveldbwalcatalogrecovery.Run{makeRun(7, operation{key: []byte{0xff, 0}, value: value, sequence: 0, kind: 1})}
	value[0] = 0xee
	query := []byte{0xff, 0}
	got, err := Lookup(runs, query, 0)
	if err != nil || !bytes.Equal(got.Point.Value, []byte{0, 1, 0xff}) || got.LogNumber != 7 {
		t.Fatalf("lookup after caller input mutation = %+v, %v", got, err)
	}
	query[0] = 0
	got.Point.Value[0] = 0xaa
	again, err := Lookup(runs, []byte{0xff, 0}, 0)
	if err != nil || !bytes.Equal(again.Point.Value, []byte{0, 1, 0xff}) {
		t.Fatalf("returned value aliased immutable run: %+v, %v", again, err)
	}
}

func TestLookupConcurrentOnImmutableRuns(t *testing.T) {
	runs := []storageleveldbwalcatalogrecovery.Run{
		makeRun(4, operation{key: []byte("k"), value: []byte("one"), sequence: 1, kind: 1}),
		makeRun(5, operation{key: []byte("k"), value: []byte("two"), sequence: 2, kind: 1}),
		makeRun(6, operation{key: []byte("k"), sequence: 3, kind: 0}),
	}
	var workers sync.WaitGroup
	workers.Add(8)
	for range 8 {
		go func() {
			defer workers.Done()
			for range 200 {
				got, err := Lookup(runs, []byte("k"), 3)
				if err != nil || got.Point.Kind != storagelsmversionedmemtable.ReadDeleted || got.Point.Sequence != 3 || got.LogNumber != 6 {
					t.Errorf("concurrent Lookup = %+v, %v", got, err)
					return
				}
			}
		}()
	}
	workers.Wait()
}

func TestLookupMatchesIndependentFoldModel(t *testing.T) {
	keys := [][]byte{nil, {0}, {0, 0xff}, {'a'}, {'a', 0}, {0x80}}
	for seed := range 80 {
		rng := rand.New(rand.NewSource(int64(27_301 + seed)))
		runCount := rng.Intn(6)
		runs := make([]storageleveldbwalcatalogrecovery.Run, 0, runCount)
		model := make([]revision, 0)
		for logIndex := range runCount {
			number := uint64(3 + logIndex*3)
			operations := make([]operation, rng.Intn(14))
			for index := range operations {
				key := keys[rng.Intn(len(keys))]
				sequence := uint64(rng.Intn(12))
				kind := uint8(rng.Intn(2))
				value := []byte{byte(seed), byte(index)}
				if rng.Intn(4) == 0 {
					value = []byte{}
				}
				operations[index] = operation{key: key, value: value, sequence: sequence, kind: kind}
				model = replaceRevision(model, key, sequence, kind, value, number)
			}
			runs = append(runs, makeRun(number, operations...))
		}
		for _, key := range keys {
			for snapshot := uint64(0); snapshot < 13; snapshot++ {
				want := modelLookup(model, key, snapshot)
				got, err := Lookup(runs, key, snapshot)
				if err != nil || got.Point.Kind != want.Point.Kind || got.Point.Sequence != want.Point.Sequence || got.LogNumber != want.LogNumber || !bytes.Equal(got.Point.Value, want.Point.Value) {
					t.Fatalf("seed=%d key=%x snapshot=%d got=%+v err=%v want=%+v", seed, key, snapshot, got, err, want)
				}
			}
		}
	}
}

func replaceRevision(revisions []revision, key []byte, sequence uint64, kind uint8, value []byte, log uint64) []revision {
	for index := range revisions {
		if bytes.Equal(revisions[index].key, key) && revisions[index].sequence == sequence && revisions[index].kind == kind {
			if log < revisions[index].log {
				return revisions
			}
			revisions[index] = revision{key: bytes.Clone(key), value: bytes.Clone(value), sequence: sequence, kind: kind, log: log}
			return revisions
		}
	}
	return append(revisions, revision{key: bytes.Clone(key), value: bytes.Clone(value), sequence: sequence, kind: kind, log: log})
}

func modelLookup(revisions []revision, key []byte, snapshot uint64) Result {
	var result Result
	found := false
	for _, candidate := range revisions {
		if !bytes.Equal(candidate.key, key) || candidate.sequence > snapshot {
			continue
		}
		candidateKind := storagelsmversionedmemtable.ReadDeleted
		if candidate.kind == uint8(internalkey.KindValue) {
			candidateKind = storagelsmversionedmemtable.ReadValue
		}
		selectedKind := result.Point.Kind
		if !found || candidate.sequence > result.Point.Sequence ||
			(candidate.sequence == result.Point.Sequence && candidateKind == storagelsmversionedmemtable.ReadValue && selectedKind == storagelsmversionedmemtable.ReadDeleted) ||
			(candidate.sequence == result.Point.Sequence && candidateKind == selectedKind && candidate.log > result.LogNumber) {
			result = Result{Point: storagelsmversionedmemtable.ReadResult{Kind: candidateKind, Sequence: candidate.sequence}, LogNumber: candidate.log}
			if candidateKind == storagelsmversionedmemtable.ReadValue {
				result.Point.Value = bytes.Clone(candidate.value)
			}
			found = true
		}
	}
	return result
}

func FuzzLookupMatchesIndependentFoldModel(f *testing.F) {
	f.Add([]byte{0, 1, 2, 'x', 1, 1, 1, 0xaa, 2, 2, 0, 'x', 3, 1, 0, 0xff})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 128 {
			input = input[:128]
		}
		keys := [][]byte{nil, {0}, {'a'}, {'a', 0}, {0xff}}
		runs := make([]storageleveldbwalcatalogrecovery.Run, 4)
		operations := make([][]operation, len(runs))
		model := make([]revision, 0)
		for offset := 0; offset+3 < len(input); offset += 4 {
			logIndex := int(input[offset]) % len(runs)
			key := keys[int(input[offset+1])%len(keys)]
			sequence := uint64(input[offset+2] % 8)
			kind := uint8(input[offset+3] % 2)
			value := []byte{input[offset], input[offset+1], input[offset+3]}
			operations[logIndex] = append(operations[logIndex], operation{key: key, value: value, sequence: sequence, kind: kind})
			model = replaceRevision(model, key, sequence, kind, value, uint64(10+logIndex))
		}
		for index := range runs {
			runs[index] = makeRun(uint64(10+index), operations[index]...)
		}
		for _, key := range keys {
			for _, snapshot := range []uint64{0, 3, 7, internalkey.MaxSequence} {
				got, err := Lookup(runs, key, snapshot)
				want := modelLookup(model, key, snapshot)
				if err != nil || got.Point.Kind != want.Point.Kind || got.Point.Sequence != want.Point.Sequence || got.LogNumber != want.LogNumber || !bytes.Equal(got.Point.Value, want.Point.Value) {
					t.Fatalf("key=%x snapshot=%d got=%+v err=%v want=%+v", key, snapshot, got, err, want)
				}
			}
		}
	})
}
