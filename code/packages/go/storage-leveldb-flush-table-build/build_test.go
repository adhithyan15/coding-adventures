package storageleveldbflushtablebuild

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"sort"
	"testing"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbwalsealinput "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-seal-input"
	storagelsminternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	storagelsmmergefrozenruns "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-merge-frozen-runs"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
	storagesstreadtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-read-table"
	storagessttableassemble "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-assemble"
)

func limits() storagessttableassemble.Limits {
	return storagessttableassemble.Limits{MaxTableBytes: 1 << 20, MaxEntries: 100, MaxDataBlockEntries: 4, RestartInterval: 2}
}

func encoded(t *testing.T, user string, sequence uint64, kind storageleveldbinternalkey.Kind) []byte {
	t.Helper()
	key, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: []byte(user), Sequence: sequence, Kind: kind})
	if err != nil {
		t.Fatal(err)
	}
	return key
}

func run(t *testing.T, entries ...storagelsmversionedmemtable.Mutation) storagelsmversionedmemtable.FrozenRun {
	t.Helper()
	memtable := storagelsmversionedmemtable.New()
	if err := memtable.ApplyBatch(entries); err != nil {
		t.Fatal(err)
	}
	return memtable.Freeze()
}

func TestBuildMergesOrderedRunsAndReturnsExactBoundsAndDetachedTable(t *testing.T) {
	active := run(t,
		storagelsmversionedmemtable.Mutation{UserKey: []byte("a"), Value: []byte("active"), Sequence: 9, Kind: storagelsminternalkey.KindValue},
		storagelsmversionedmemtable.Mutation{UserKey: []byte("b"), Sequence: 4, Kind: storagelsminternalkey.KindDeletion},
		storagelsmversionedmemtable.Mutation{UserKey: []byte("d"), Value: []byte("tail"), Sequence: 3, Kind: storagelsminternalkey.KindValue},
	)
	recovered := run(t,
		storagelsmversionedmemtable.Mutation{UserKey: []byte("a"), Value: []byte("older duplicate"), Sequence: 9, Kind: storagelsminternalkey.KindValue},
		storagelsmversionedmemtable.Mutation{UserKey: []byte("a"), Value: []byte("old"), Sequence: 2, Kind: storagelsminternalkey.KindValue},
		storagelsmversionedmemtable.Mutation{UserKey: []byte("c"), Value: []byte("middle"), Sequence: 5, Kind: storagelsminternalkey.KindValue},
	)
	input := storageleveldbwalsealinput.Input{Runs: []storagelsmversionedmemtable.FrozenRun{active, recovered}, LastSequence: 9}
	result, err := Build(input, limits())
	if err != nil {
		t.Fatal(err)
	}
	wantFirst := encoded(t, "a", 9, storageleveldbinternalkey.Value)
	wantLast := encoded(t, "d", 3, storageleveldbinternalkey.Value)
	if !result.HasTable || len(result.Data) == 0 || result.Receipt.EntryCount != 5 || result.Receipt.FileBytes != uint64(len(result.Data)) || !bytes.Equal(result.SmallestInternalKey, wantFirst) || !bytes.Equal(result.LargestInternalKey, wantLast) {
		t.Fatalf("result=%+v data=%d", result, len(result.Data))
	}
	input.Runs[0] = storagelsmversionedmemtable.FrozenRun{}
	if !bytes.Equal(result.SmallestInternalKey, wantFirst) || !bytes.Equal(result.LargestInternalKey, wantLast) {
		t.Fatal("result bounds alias the caller's run slice")
	}
	table, err := storagesstreadtable.Open(bytes.NewReader(result.Data), int64(len(result.Data)), storageleveldbinternalkey.Compare)
	if err != nil {
		t.Fatal(err)
	}
	for _, expected := range []struct {
		key   []byte
		value string
	}{
		{encoded(t, "a", 9, storageleveldbinternalkey.Value), "active"},
		{encoded(t, "a", 2, storageleveldbinternalkey.Value), "old"},
		{encoded(t, "b", 4, storageleveldbinternalkey.Deletion), ""},
		{encoded(t, "c", 5, storageleveldbinternalkey.Value), "middle"},
		{encoded(t, "d", 3, storageleveldbinternalkey.Value), "tail"},
	} {
		entry, ok, err := table.LowerBound(expected.key)
		if err != nil || !ok || !bytes.Equal(entry.Key, expected.key) || string(entry.Value) != expected.value {
			t.Fatalf("LowerBound(%x)=(%+v,%v,%v)", expected.key, entry, ok, err)
		}
	}
	if got, ok, err := table.Get(wantFirst); err != nil || !ok || string(got) != "active" {
		t.Fatalf("duplicate precedence value=(%q,%v,%v)", got, ok, err)
	}
}

func TestBuildEmptyHasNoSSTButStillValidatesAssemblerLimitsAndCutoff(t *testing.T) {
	input := storageleveldbwalsealinput.Input{LastSequence: 0}
	result, err := Build(input, limits())
	if err != nil || !reflect.DeepEqual(result, Result{}) {
		t.Fatalf("empty result=%+v err=%v", result, err)
	}
	invalidLimits := limits()
	invalidLimits.MaxEntries = 0
	if result, err := Build(input, invalidLimits); !errors.Is(err, storagessttableassemble.ErrInvalidLimits) || !reflect.DeepEqual(result, Result{}) {
		t.Fatalf("empty invalid limits=(%+v,%v)", result, err)
	}
	input.LastSequence = storageleveldbinternalkey.MaxSequence + 1
	if result, err := Build(input, limits()); !errors.Is(err, storageleveldbinternalkey.ErrSequence) || !reflect.DeepEqual(result, Result{}) {
		t.Fatalf("empty invalid cutoff=(%+v,%v)", result, err)
	}
}

func TestBuildPreservesLowerRefusalsAndReturnsNoPartialResult(t *testing.T) {
	newer := run(t, storagelsmversionedmemtable.Mutation{UserKey: []byte("a"), Value: []byte("x"), Sequence: 2, Kind: storagelsminternalkey.KindValue})
	input := storageleveldbwalsealinput.Input{Runs: []storagelsmversionedmemtable.FrozenRun{newer}, LastSequence: 1}
	if result, err := Build(input, limits()); err != storagessttableassemble.ErrSequenceBeyondCutoff || !reflect.DeepEqual(result, Result{}) {
		t.Fatalf("cutoff refusal=(%+v,%v)", result, err)
	}
	input.Runs = make([]storagelsmversionedmemtable.FrozenRun, storagelsmmergefrozenruns.MaxRuns+1)
	if result, err := Build(input, limits()); err != storagelsmmergefrozenruns.ErrTooManyRuns || !reflect.DeepEqual(result, Result{}) {
		t.Fatalf("run-bound refusal=(%+v,%v)", result, err)
	}
}

func modelEntries(runs []storagelsmversionedmemtable.FrozenRun) []storagelsmversionedmemtable.Entry {
	entries := make([]storagelsmversionedmemtable.Entry, 0)
	for _, run := range runs {
		for index := 0; index < run.Len(); index++ {
			entry, _ := run.EntryAt(index)
			entries = append(entries, entry)
		}
	}
	sort.SliceStable(entries, func(i, j int) bool {
		order, _ := storageleveldbinternalkey.Compare(entries[i].InternalKey, entries[j].InternalKey)
		return order < 0
	})
	unique := entries[:0]
	for _, entry := range entries {
		if len(unique) == 0 || !bytes.Equal(unique[len(unique)-1].InternalKey, entry.InternalKey) {
			unique = append(unique, entry)
		}
	}
	return unique
}

func FuzzBuildPreservesMergedVersionsAndBounds(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 0x80, 0x81, 0x83})
	f.Add([]byte{0xff, 0x7f, 0x01})
	f.Fuzz(func(t *testing.T, inputBytes []byte) {
		if len(inputBytes) > 24 {
			t.Skip()
		}
		memtables := []*storagelsmversionedmemtable.Memtable{storagelsmversionedmemtable.New(), storagelsmversionedmemtable.New()}
		for index, value := range inputBytes {
			user := []byte(fmt.Sprintf("k%d", (value>>5)&3))
			sequence := uint64((value >> 1) & 15)
			if value&0x80 != 0 {
				sequence += 16
			}
			mutation := storagelsmversionedmemtable.Mutation{UserKey: user, Sequence: sequence, Kind: storagelsminternalkey.KindValue, Value: []byte{byte(index), value}}
			if value&1 == 0 {
				mutation.Kind = storagelsminternalkey.KindDeletion
			}
			if err := memtables[int(value>>7)].ApplyBatch([]storagelsmversionedmemtable.Mutation{mutation}); err != nil {
				t.Fatal(err)
			}
		}
		runs := []storagelsmversionedmemtable.FrozenRun{memtables[0].Freeze(), memtables[1].Freeze()}
		want := modelEntries(runs)
		input := storageleveldbwalsealinput.Input{Runs: runs, LastSequence: storageleveldbinternalkey.MaxSequence}
		result, err := Build(input, limits())
		if err != nil {
			t.Fatal(err)
		}
		if len(want) == 0 {
			if !reflect.DeepEqual(result, Result{}) {
				t.Fatalf("empty model yielded result=%+v", result)
			}
			return
		}
		if !result.HasTable || result.Receipt.EntryCount != uint64(len(want)) || !bytes.Equal(result.SmallestInternalKey, want[0].InternalKey) || !bytes.Equal(result.LargestInternalKey, want[len(want)-1].InternalKey) {
			t.Fatalf("result=%+v, model entries=%d", result, len(want))
		}
		table, err := storagesstreadtable.Open(bytes.NewReader(result.Data), int64(len(result.Data)), storageleveldbinternalkey.Compare)
		if err != nil {
			t.Fatal(err)
		}
		for _, expected := range want {
			got, ok, err := table.LowerBound(expected.InternalKey)
			if err != nil || !ok || !bytes.Equal(got.Key, expected.InternalKey) || !bytes.Equal(got.Value, expected.Value) {
				t.Fatalf("table entry(%x)=(%+v,%v,%v), want %+v", expected.InternalKey, got, ok, err, expected)
			}
		}
	})
}
