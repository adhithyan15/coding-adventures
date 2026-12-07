package storageleveldbpointfileselection

import (
	"bytes"
	"encoding/binary"
	"fmt"
	"math"
	"slices"
	"sync"
	"testing"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbfileversion "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-version"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldblevelfiles "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-level-files"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

func internal(user []byte, sequence uint64, kind byte) []byte {
	wire := make([]byte, len(user)+8)
	copy(wire, user)
	binary.LittleEndian.PutUint64(wire[len(user):], sequence<<8|uint64(kind))
	return wire
}

func pointFile(t *testing.T, level uint32, number uint64, smallestUser []byte, smallestSequence uint64, largestUser []byte, largestSequence uint64) storageleveldbfilerange.File {
	t.Helper()
	file, err := storageleveldbfilerange.New(storageleveldbversionedit.NewFile{
		Level: level, Number: number, FileSize: number + 100,
		Smallest: internal(smallestUser, smallestSequence, 1),
		Largest:  internal(largestUser, largestSequence, 0),
	})
	if err != nil {
		t.Fatal(err)
	}
	return file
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

func wantMetadata(t *testing.T, version storageleveldbfileversion.Version, level uint32, number uint64) storageleveldbfilerange.Metadata {
	t.Helper()
	list, ok := version.Level(level)
	if !ok {
		t.Fatalf("level %d missing", level)
	}
	for index := 0; index < list.Len(); index++ {
		file, ok := list.At(index)
		if !ok {
			t.Fatalf("level %d index %d missing", level, index)
		}
		metadata, ok := file.Metadata()
		if ok && metadata.Number == number {
			return metadata
		}
	}
	t.Fatalf("file %d in level %d missing", number, level)
	return storageleveldbfilerange.Metadata{}
}

func TestSelectLevelZeroNewestFirstThenHigherLevels(t *testing.T) {
	version := versionFor(t, map[uint32][]storageleveldbfilerange.File{
		0: {
			pointFile(t, 0, 2, []byte("a"), 9, []byte("k"), 0),
			pointFile(t, 0, 10, []byte("k"), 8, []byte("r"), 0),
			pointFile(t, 0, 5, []byte("g"), 7, []byte("m"), 0),
		},
		1: {
			pointFile(t, 1, 21, []byte("same"), 20, []byte("same"), 15),
			pointFile(t, 1, 22, []byte("same"), 10, []byte("same"), 5),
		},
		2: {
			pointFile(t, 2, 30, []byte("b"), 0, []byte("b"), 0),
			pointFile(t, 2, 31, []byte("d"), 0, []byte("d"), 0),
			pointFile(t, 2, 32, []byte("f"), 0, []byte("f"), 0),
		},
		3: {pointFile(t, 3, 40, []byte("target"), 10, []byte("target"), 0)},
		4: {pointFile(t, 4, 50, []byte("target"), 10, []byte("target"), 0)},
		5: {pointFile(t, 5, 60, []byte("target"), 10, []byte("target"), 0)},
		6: {pointFile(t, 6, 70, []byte("target"), 10, []byte("target"), 0)},
	})

	got, err := Select(version, []byte("k"), 7)
	want := []storageleveldbfilerange.Metadata{
		wantMetadata(t, version, 0, 10),
		wantMetadata(t, version, 0, 5),
		wantMetadata(t, version, 0, 2),
	}
	if err != nil || !slices.Equal(got, want) {
		t.Fatalf("L0 order = %#v, %v; want %#v", got, err, want)
	}

	got, err = Select(version, []byte("same"), 12)
	if err != nil || !slices.Equal(got, []storageleveldbfilerange.Metadata{wantMetadata(t, version, 1, 22)}) {
		t.Fatalf("same-user disjoint internal ranges = %#v, %v", got, err)
	}
	got, err = Select(version, []byte("same"), 16)
	if err != nil || !slices.Equal(got, []storageleveldbfilerange.Metadata{wantMetadata(t, version, 1, 21)}) {
		t.Fatalf("first same-user range = %#v, %v", got, err)
	}

	higherOnly := versionFor(t, map[uint32][]storageleveldbfilerange.File{
		2: {
			pointFile(t, 2, 30, []byte("b"), 0, []byte("b"), 0),
			pointFile(t, 2, 31, []byte("d"), 0, []byte("d"), 0),
			pointFile(t, 2, 32, []byte("f"), 0, []byte("f"), 0),
		},
	})
	got, err = Select(higherOnly, []byte("c"), 0)
	if err != nil || len(got) != 0 {
		t.Fatalf("gap candidate was admitted = %#v, %v", got, err)
	}
	got, err = Select(higherOnly, []byte("d"), 0)
	if err != nil || !slices.Equal(got, []storageleveldbfilerange.Metadata{wantMetadata(t, higherOnly, 2, 31)}) {
		t.Fatalf("exact higher-level boundary = %#v, %v", got, err)
	}

	got, err = Select(version, []byte("target"), 0)
	want = []storageleveldbfilerange.Metadata{
		wantMetadata(t, version, 3, 40), wantMetadata(t, version, 4, 50),
		wantMetadata(t, version, 5, 60), wantMetadata(t, version, 6, 70),
	}
	if err != nil || !slices.Equal(got, want) {
		t.Fatalf("higher levels in visit order = %#v, %v; want %#v", got, err, want)
	}
}

func TestSelectBinarySearchBoundariesAndDetachedMetadata(t *testing.T) {
	files := make([]storageleveldbfilerange.File, 1024)
	for index := range files {
		key := []byte(fmt.Sprintf("key-%04d", index*2))
		files[index] = pointFile(t, 1, uint64(index+1), key, 1, key, 1)
	}
	version := versionFor(t, map[uint32][]storageleveldbfilerange.File{1: files})
	for _, query := range []struct {
		key  []byte
		want uint64
	}{
		{key: []byte("key-0000"), want: 1},
		{key: []byte("key-1024"), want: 513},
		{key: []byte("key-2046"), want: 1024},
		{key: []byte("key-9999"), want: 0},
	} {
		got, err := Select(version, query.key, 2)
		if err != nil {
			t.Fatalf("query %q: %v", query.key, err)
		}
		if query.want == 0 {
			if got != nil {
				t.Fatalf("query %q = %#v, want nil", query.key, got)
			}
			continue
		}
		want := []storageleveldbfilerange.Metadata{wantMetadata(t, version, 1, query.want)}
		if !slices.Equal(got, want) {
			t.Fatalf("query %q = %#v, want %#v", query.key, got, want)
		}
		got[0].Number++
		again, err := Select(version, query.key, 2)
		if err != nil || !slices.Equal(again, want) {
			t.Fatalf("query result mutated Version: %#v, %v", again, err)
		}
	}
}

func TestSelectRejectsHigherLevelGap(t *testing.T) {
	version := versionFor(t, map[uint32][]storageleveldbfilerange.File{
		2: {
			pointFile(t, 2, 30, []byte("b"), 0, []byte("b"), 0),
			pointFile(t, 2, 31, []byte("d"), 0, []byte("d"), 0),
			pointFile(t, 2, 32, []byte("f"), 0, []byte("f"), 0),
		},
	})
	got, err := Select(version, []byte("c"), 0)
	if err != nil || got != nil {
		t.Fatalf("gap candidate was admitted = %#v, %v", got, err)
	}
}

func TestSelectRefusalPrecedenceAndNoCandidate(t *testing.T) {
	if got, err := Select(storageleveldbfileversion.Version{}, []byte("k"), math.MaxUint64); got != nil || err != ErrUnconfiguredVersion {
		t.Fatalf("zero version = %#v, %v", got, err)
	}
	version := versionFor(t, map[uint32][]storageleveldbfilerange.File{})
	if got, err := Select(version, []byte("k"), storageleveldbinternalkey.MaxSequence+1); got != nil || err != storageleveldbinternalkey.ErrSequence {
		t.Fatalf("invalid sequence = %#v, %v", got, err)
	}
	if got, err := Select(version, []byte("k"), 0); got != nil || err != nil {
		t.Fatalf("empty configured version = %#v, %v", got, err)
	}
}

func TestSelectConcurrentImmutableVersions(t *testing.T) {
	version := versionFor(t, map[uint32][]storageleveldbfilerange.File{
		0: {
			pointFile(t, 0, 3, []byte("a"), 1, []byte("z"), 0),
			pointFile(t, 0, 9, []byte("a"), 2, []byte("z"), 0),
		},
		2: {pointFile(t, 2, 12, []byte("m"), 4, []byte("t"), 0)},
	})
	want := []storageleveldbfilerange.Metadata{wantMetadata(t, version, 0, 9), wantMetadata(t, version, 0, 3), wantMetadata(t, version, 2, 12)}
	var group sync.WaitGroup
	for worker := 0; worker < 16; worker++ {
		group.Add(1)
		go func() {
			defer group.Done()
			for i := 0; i < 100; i++ {
				got, err := Select(version, []byte("m"), 5)
				if err != nil || !slices.Equal(got, want) {
					t.Errorf("concurrent Select = %#v, %v", got, err)
					return
				}
			}
		}()
	}
	group.Wait()
}

func FuzzSelectMatchesLinearModel(f *testing.F) {
	f.Add([]byte("d"), uint64(5))
	f.Add([]byte{0, 0xff}, uint64(0))
	f.Add([]byte("same"), uint64(12))
	f.Fuzz(func(t *testing.T, user []byte, snapshot uint64) {
		if len(user) > 64 || snapshot > storageleveldbinternalkey.MaxSequence {
			return
		}
		version := fuzzVersion(t)
		got, err := Select(version, user, snapshot)
		if err != nil {
			t.Fatalf("Select: %v", err)
		}
		want := linearSelection(t, version, user, snapshot)
		if !slices.Equal(got, want) {
			t.Fatalf("Select(%x,%d)=%#v, want %#v", user, snapshot, got, want)
		}
	})
}

func fuzzVersion(t *testing.T) storageleveldbfileversion.Version {
	t.Helper()
	return versionFor(t, map[uint32][]storageleveldbfilerange.File{
		0: {
			pointFile(t, 0, 4, []byte("a"), 9, []byte("m"), 0),
			pointFile(t, 0, 7, []byte("h"), 8, []byte("z"), 0),
		},
		1: {
			pointFile(t, 1, 10, []byte("b"), 20, []byte("b"), 12),
			pointFile(t, 1, 11, []byte("b"), 8, []byte("b"), 2),
			pointFile(t, 1, 12, []byte("d"), 10, []byte("d"), 0),
			pointFile(t, 1, 13, []byte("f"), 10, []byte("f"), 0),
		},
		2: {pointFile(t, 2, 20, []byte{0, 0xff}, 1, []byte{0, 0xff}, 0)},
		3: {pointFile(t, 3, 30, []byte("z"), 1, []byte("z"), 0)},
	})
}

func linearSelection(t *testing.T, version storageleveldbfileversion.Version, user []byte, snapshot uint64) []storageleveldbfilerange.Metadata {
	t.Helper()
	probe := internal(user, snapshot, 1)
	var l0 []storageleveldbfilerange.Metadata
	for level := uint32(0); level <= 6; level++ {
		list, _ := version.Level(level)
		var files []storageleveldbfilerange.File
		for index := 0; index < list.Len(); index++ {
			file, _ := list.At(index)
			files = append(files, file)
		}
		if level == 0 {
			for _, file := range files {
				entry := file.Entry()
				small, _ := storageleveldbinternalkey.Parse(entry.Smallest)
				large, _ := storageleveldbinternalkey.Parse(entry.Largest)
				if bytes.Compare(user, small.UserKey) >= 0 && bytes.Compare(user, large.UserKey) <= 0 {
					metadata, _ := file.Metadata()
					l0 = append(l0, metadata)
				}
			}
			slices.SortFunc(l0, func(left, right storageleveldbfilerange.Metadata) int {
				if left.Number > right.Number {
					return -1
				}
				if left.Number < right.Number {
					return 1
				}
				return 0
			})
			continue
		}
		var candidate *storageleveldbfilerange.File
		for index := range files {
			entry := files[index].Entry()
			order, err := referenceInternalCompare(entry.Largest, probe)
			if err != nil {
				t.Fatal(err)
			}
			if order >= 0 {
				candidate = &files[index]
				break
			}
		}
		if candidate != nil {
			entry := candidate.Entry()
			small, _ := storageleveldbinternalkey.Parse(entry.Smallest)
			if bytes.Compare(small.UserKey, user) <= 0 {
				metadata, _ := candidate.Metadata()
				l0 = append(l0, metadata)
			}
		}
	}
	return l0
}

func referenceInternalCompare(left, right []byte) (int, error) {
	if len(left) < 8 || len(right) < 8 {
		return 0, storageleveldbinternalkey.ErrTruncated
	}
	leftEnd, rightEnd := len(left)-8, len(right)-8
	if order := bytes.Compare(left[:leftEnd], right[:rightEnd]); order != 0 {
		return order, nil
	}
	leftTag := binary.LittleEndian.Uint64(left[leftEnd:])
	rightTag := binary.LittleEndian.Uint64(right[rightEnd:])
	leftKind, rightKind := leftTag&0xff, rightTag&0xff
	if leftKind > 1 || rightKind > 1 {
		return 0, storageleveldbinternalkey.ErrKind
	}
	leftSequence, rightSequence := leftTag>>8, rightTag>>8
	if leftSequence > rightSequence || (leftSequence == rightSequence && leftKind > rightKind) {
		return -1, nil
	}
	if leftSequence < rightSequence || (leftSequence == rightSequence && leftKind < rightKind) {
		return 1, nil
	}
	return 0, nil
}

func TestInternalReferenceParityOnRandomPairs(t *testing.T) {
	for sequenceA := uint64(0); sequenceA <= 16; sequenceA++ {
		for sequenceB := uint64(0); sequenceB <= 16; sequenceB++ {
			for kindA := byte(0); kindA <= 1; kindA++ {
				for kindB := byte(0); kindB <= 1; kindB++ {
					left := internal([]byte{byte(sequenceA), 0xff}, sequenceA, kindA)
					right := internal([]byte{byte(sequenceB), 0xff}, sequenceB, kindB)
					got, err := storageleveldbinternalkey.Compare(left, right)
					want, wantErr := referenceInternalCompare(left, right)
					if err != wantErr || got != want {
						t.Fatalf("Compare(%x,%x)=%d,%v; want %d,%v", left, right, got, err, want, wantErr)
					}
				}
			}
		}
	}
}
