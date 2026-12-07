package storageleveldbversionpoint

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math"
	"slices"
	"sync"
	"sync/atomic"
	"testing"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbfileversion "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-version"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldblevelfiles "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-level-files"
	storageleveldbselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-point-file-selection"
	storageleveldbtablepoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

var errCallback = errors.New("table callback failure")

func internal(user []byte, sequence uint64, kind storageleveldbinternalkey.Kind) []byte {
	key := append([]byte(nil), user...)
	var tag [8]byte
	binary.LittleEndian.PutUint64(tag[:], sequence<<8|uint64(kind))
	return append(key, tag[:]...)
}

func pointFile(t *testing.T, level uint32, number uint64, smallUser []byte, smallSequence uint64, largeUser []byte, largeSequence uint64) storageleveldbfilerange.File {
	t.Helper()
	file, err := storageleveldbfilerange.New(storageleveldbversionedit.NewFile{
		Level: level, Number: number, FileSize: number + 100,
		Smallest: internal(smallUser, smallSequence, storageleveldbinternalkey.Value),
		Largest:  internal(largeUser, largeSequence, storageleveldbinternalkey.Deletion),
	})
	if err != nil {
		t.Fatal(err)
	}
	return file
}

func testVersion(t *testing.T) storageleveldbfileversion.Version {
	t.Helper()
	return versionFor(t, map[uint32][]storageleveldbfilerange.File{
		0: {
			pointFile(t, 0, 5, []byte("a"), 10, []byte("z"), 0),
			pointFile(t, 0, 10, []byte("a"), 9, []byte("z"), 0),
		},
		2: {pointFile(t, 2, 20, []byte("a"), 20, []byte("z"), 0)},
	})
}

func versionFor(t *testing.T, filesByLevel map[uint32][]storageleveldbfilerange.File) storageleveldbfileversion.Version {
	t.Helper()
	levels := make([]storageleveldblevelfiles.List, 0, len(filesByLevel))
	for level, files := range filesByLevel {
		list, err := storageleveldblevelfiles.New(level, files)
		if err != nil {
			t.Fatal(err)
		}
		levels = append(levels, list)
	}
	version, err := storageleveldbfileversion.New(levels)
	if err != nil {
		t.Fatal(err)
	}
	return version
}

func zeroResult(result Result) bool {
	return result.Point.Kind == storageleveldbtablepoint.Missing && result.Point.Sequence == 0 && result.Point.Value == nil && result.FileNumber == 0
}

func TestLookupVisitsLevelZeroNewestFirstAndStopsOnValueOrDeletion(t *testing.T) {
	version := testVersion(t)
	var visited []uint64
	read := ReadTable(func(file storageleveldbfilerange.Metadata, user []byte, snapshot uint64) (storageleveldbtablepoint.Result, error) {
		visited = append(visited, file.Number)
		if !bytes.Equal(user, []byte("k")) || snapshot != 8 {
			t.Fatalf("callback query=%x@%d", user, snapshot)
		}
		return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: 8, Value: []byte("newest")}, nil
	})
	got, err := Lookup(version, read, []byte("k"), 8)
	if err != nil || got.FileNumber != 10 || got.Point.Kind != storageleveldbtablepoint.Value || got.Point.Sequence != 8 || string(got.Point.Value) != "newest" || !slices.Equal(visited, []uint64{10}) {
		t.Fatalf("newest L0 hit=%+v,%v visited=%v", got, err, visited)
	}

	visited = nil
	read = func(file storageleveldbfilerange.Metadata, user []byte, snapshot uint64) (storageleveldbtablepoint.Result, error) {
		visited = append(visited, file.Number)
		return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Deleted, Sequence: 7}, nil
	}
	got, err = Lookup(version, read, []byte("k"), 8)
	if err != nil || got.FileNumber != 10 || got.Point.Kind != storageleveldbtablepoint.Deleted || got.Point.Sequence != 7 || got.Point.Value != nil || !slices.Equal(visited, []uint64{10}) {
		t.Fatalf("newest L0 tombstone=%+v,%v visited=%v", got, err, visited)
	}
}

func TestLookupFallsThroughMissesIntoHigherLevelsAndReturnsFileIdentity(t *testing.T) {
	version := testVersion(t)
	var visited []storageleveldbfilerange.Metadata
	read := ReadTable(func(file storageleveldbfilerange.Metadata, user []byte, snapshot uint64) (storageleveldbtablepoint.Result, error) {
		visited = append(visited, file)
		if file.Number == 20 {
			return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: 3, Value: []byte("higher")}, nil
		}
		return storageleveldbtablepoint.Result{}, nil
	})
	got, err := Lookup(version, read, []byte("k"), 8)
	wantVisit := []storageleveldbfilerange.Metadata{{Level: 0, Number: 10, FileSize: 110}, {Level: 0, Number: 5, FileSize: 105}, {Level: 2, Number: 20, FileSize: 120}}
	if err != nil || got.FileNumber != 20 || got.Point.Kind != storageleveldbtablepoint.Value || got.Point.Sequence != 3 || string(got.Point.Value) != "higher" || !slices.Equal(visited, wantVisit) {
		t.Fatalf("fallthrough result=%+v,%v visits=%#v", got, err, visited)
	}

	visited = nil
	got, err = Lookup(version, func(file storageleveldbfilerange.Metadata, _ []byte, _ uint64) (storageleveldbtablepoint.Result, error) {
		visited = append(visited, file)
		return storageleveldbtablepoint.Result{}, nil
	}, []byte("k"), 8)
	if err != nil || !zeroResult(got) || !slices.Equal(visited, wantVisit) {
		t.Fatalf("complete miss=%+v,%v visits=%#v", got, err, visited)
	}

	visited = nil
	got, err = Lookup(version, func(file storageleveldbfilerange.Metadata, _ []byte, _ uint64) (storageleveldbtablepoint.Result, error) {
		visited = append(visited, file)
		return storageleveldbtablepoint.Result{}, nil
	}, []byte("zz"), 8)
	if err != nil || !zeroResult(got) || len(visited) != 0 {
		t.Fatalf("no candidate=%+v,%v visits=%#v", got, err, visited)
	}
}

func TestLookupRefusalPrecedenceAndCallbackResultValidation(t *testing.T) {
	if got, err := Lookup(storageleveldbfileversion.Version{}, nil, []byte("k"), math.MaxUint64); !zeroResult(got) || err != ErrNilReadTable {
		t.Fatalf("nil callback precedence=%+v,%v", got, err)
	}
	if got, err := Lookup(storageleveldbfileversion.Version{}, func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
		panic("callback on invalid version")
	}, []byte("k"), math.MaxUint64); !zeroResult(got) || err != storageleveldbselection.ErrUnconfiguredVersion {
		t.Fatalf("unconfigured version=%+v,%v", got, err)
	}
	version := testVersion(t)
	var calls int
	if got, err := Lookup(version, func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
		calls++
		return storageleveldbtablepoint.Result{}, nil
	}, []byte("k"), storageleveldbinternalkey.MaxSequence+1); !zeroResult(got) || err != storageleveldbinternalkey.ErrSequence || calls != 0 {
		t.Fatalf("sequence refusal=%+v,%v calls=%d", got, err, calls)
	}

	for _, test := range []struct {
		name   string
		result storageleveldbtablepoint.Result
		want   error
	}{
		{name: "unknown kind", result: storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Kind(99)}, want: ErrInvalidPointResult},
		{name: "missing sequence", result: storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Missing, Sequence: 1}, want: ErrInvalidPointResult},
		{name: "missing payload", result: storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Missing, Value: []byte{}}, want: ErrInvalidPointResult},
		{name: "deletion payload", result: storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Deleted, Sequence: 1, Value: []byte("bad")}, want: ErrInvalidPointResult},
		{name: "value after snapshot", result: storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: 9, Value: []byte("future")}, want: ErrPointAfterSnapshot},
		{name: "deletion after snapshot", result: storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Deleted, Sequence: 9}, want: ErrPointAfterSnapshot},
	} {
		t.Run(test.name, func(t *testing.T) {
			calls := 0
			got, err := Lookup(version, func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
				calls++
				return test.result, nil
			}, []byte("k"), 8)
			if !zeroResult(got) || err != test.want || calls != 1 {
				t.Fatalf("invalid callback result=%+v,%v calls=%d, want %v", got, err, calls, test.want)
			}
		})
	}

	calls = 0
	if got, err := Lookup(version, func(storageleveldbfilerange.Metadata, []byte, uint64) (storageleveldbtablepoint.Result, error) {
		calls++
		return storageleveldbtablepoint.Result{}, errCallback
	}, []byte("k"), 8); !zeroResult(got) || err != errCallback || calls != 1 {
		t.Fatalf("callback error=%+v,%v calls=%d", got, err, calls)
	}
}

func TestLookupReturnsDetachedScalarFileMetadataAndInputUnchanged(t *testing.T) {
	version := testVersion(t)
	user := []byte{0, 0xff, 'k'}
	originalUser := bytes.Clone(user)
	version = versionFor(t, map[uint32][]storageleveldbfilerange.File{
		0: {pointFile(t, 0, 10, []byte{0}, 9, []byte{0xff}, 0)},
	})
	got, err := Lookup(version, func(file storageleveldbfilerange.Metadata, key []byte, snapshot uint64) (storageleveldbtablepoint.Result, error) {
		if !bytes.Equal(key, originalUser) || snapshot != 5 || file.Number != 10 {
			t.Fatalf("callback args=%#v/%x@%d", file, key, snapshot)
		}
		file.Number = math.MaxUint64
		return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: snapshot, Value: []byte("owned")}, nil
	}, user, 5)
	if err != nil || got.FileNumber != 10 || got.Point.Kind != storageleveldbtablepoint.Value || string(got.Point.Value) != "owned" || !bytes.Equal(user, originalUser) {
		t.Fatalf("lookup=%+v,%v input=%x", got, err, user)
	}
}

func TestLookupUsesPointKindToDistinguishZeroNumberHit(t *testing.T) {
	version := versionFor(t, map[uint32][]storageleveldbfilerange.File{
		0: {pointFile(t, 0, 0, []byte("k"), 3, []byte("k"), 1)},
	})
	calls := 0
	got, err := Lookup(version, func(file storageleveldbfilerange.Metadata, _ []byte, snapshot uint64) (storageleveldbtablepoint.Result, error) {
		calls++
		if file.Number != 0 || snapshot != 3 {
			t.Fatalf("zero-number callback metadata=%#v snapshot=%d", file, snapshot)
		}
		return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: 2, Value: []byte("zero-number file")}, nil
	}, []byte("k"), 3)
	if err != nil || got.FileNumber != 0 || got.Point.Kind != storageleveldbtablepoint.Value || got.Point.Sequence != 2 || string(got.Point.Value) != "zero-number file" || calls != 1 {
		t.Fatalf("zero-number hit=%+v,%v calls=%d", got, err, calls)
	}
}

func TestLookupConcurrentReadOnlyCalls(t *testing.T) {
	version := testVersion(t)
	var calls atomic.Int64
	read := ReadTable(func(file storageleveldbfilerange.Metadata, user []byte, snapshot uint64) (storageleveldbtablepoint.Result, error) {
		calls.Add(1)
		return storageleveldbtablepoint.Result{}, nil
	})
	var group sync.WaitGroup
	for worker := 0; worker < 12; worker++ {
		group.Add(1)
		go func() {
			defer group.Done()
			for i := 0; i < 50; i++ {
				got, err := Lookup(version, read, []byte("k"), 8)
				if err != nil || !zeroResult(got) {
					t.Errorf("concurrent Lookup=%+v,%v", got, err)
					return
				}
			}
		}()
	}
	group.Wait()
	if got := calls.Load(); got != 12*50*3 {
		t.Fatalf("callback calls=%d, want %d", got, 12*50*3)
	}
}

func FuzzLookupPointPlan(f *testing.F) {
	f.Add([]byte("k"), uint64(8))
	f.Add([]byte("zz"), uint64(0))
	f.Add([]byte{0, 0xff}, uint64(5))
	f.Fuzz(func(t *testing.T, user []byte, snapshot uint64) {
		if len(user) > 128 || snapshot > storageleveldbinternalkey.MaxSequence {
			return
		}
		version := testVersion(t)
		calls := make([]storageleveldbfilerange.Metadata, 0)
		read := ReadTable(func(file storageleveldbfilerange.Metadata, key []byte, seq uint64) (storageleveldbtablepoint.Result, error) {
			if !bytes.Equal(key, user) || seq != snapshot {
				t.Fatalf("callback query changed: %x@%d", key, seq)
			}
			calls = append(calls, file)
			switch {
			case file.Number == 10 && bytes.Equal(user, []byte("a")) && snapshot >= 2:
				return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: 2, Value: []byte("first")}, nil
			case file.Number == 5 && bytes.Equal(user, []byte("k")) && snapshot >= 3:
				return storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Deleted, Sequence: 3}, nil
			default:
				return storageleveldbtablepoint.Result{}, nil
			}
		})
		got, err := Lookup(version, read, user, snapshot)
		if err != nil {
			t.Fatal(err)
		}
		plan, err := storageleveldbselection.Select(version, user, snapshot)
		if err != nil {
			t.Fatal(err)
		}
		var want Result
		wantCalls := 0
		for _, file := range plan {
			wantCalls++
			if file.Number == 10 && bytes.Equal(user, []byte("a")) && snapshot >= 2 {
				want = Result{Point: storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Value, Sequence: 2, Value: []byte("first")}, FileNumber: 10}
				break
			}
			if file.Number == 5 && bytes.Equal(user, []byte("k")) && snapshot >= 3 {
				want = Result{Point: storageleveldbtablepoint.Result{Kind: storageleveldbtablepoint.Deleted, Sequence: 3}, FileNumber: 5}
				break
			}
		}
		if got.FileNumber != want.FileNumber || got.Point.Kind != want.Point.Kind || got.Point.Sequence != want.Point.Sequence || !bytes.Equal(got.Point.Value, want.Point.Value) || len(calls) != wantCalls {
			t.Fatalf("Lookup(%x@%d)=%+v calls=%d, want %+v calls=%d", user, snapshot, got, len(calls), want, wantCalls)
		}
	})
}
