package storageleveldblevelfiles

import (
	"encoding/binary"
	"math"
	"sync"
	"testing"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

func internal(user []byte, sequence uint64, kind byte) []byte {
	key := make([]byte, len(user)+8)
	copy(key, user)
	binary.LittleEndian.PutUint64(key[len(user):], sequence<<8|uint64(kind))
	return key
}

func file(t *testing.T, level uint32, number uint64, smallest, largest []byte) storageleveldbfilerange.File {
	t.Helper()
	result, err := storageleveldbfilerange.New(storageleveldbversionedit.NewFile{
		Level: level, Number: number, FileSize: math.MaxUint64,
		Smallest: smallest, Largest: largest,
	})
	if err != nil {
		t.Fatal(err)
	}
	return result
}

func fileNumber(file storageleveldbfilerange.File) uint64 {
	return file.Entry().Number
}

func TestZeroAndConfiguredEmptyList(t *testing.T) {
	var zero List
	if level, ok := zero.Level(); level != 0 || ok || zero.Len() != 0 {
		t.Fatalf("zero list = level %d/%v, len %d", level, ok, zero.Len())
	}
	if got, ok := zero.At(0); ok || got.Entry().Number != 0 {
		t.Fatalf("zero At = %#v, %v", got, ok)
	}
	if list, err := New(4, nil); err != nil {
		t.Fatal(err)
	} else if level, ok := list.Level(); level != 4 || !ok || list.Len() != 0 {
		t.Fatalf("configured empty = level %d/%v len %d", level, ok, list.Len())
	} else if _, ok := list.At(-1); ok {
		t.Fatal("negative position admitted")
	}
}

func TestAdmissionErrorPrecedence(t *testing.T) {
	if list, err := New(7, []storageleveldbfilerange.File{{}}); !isZeroList(list) || err != ErrLevel {
		t.Fatalf("bad selected level = %#v, %v", list, err)
	}
	valid := file(t, 0, 1, internal([]byte("a"), 0, 1), internal([]byte("z"), 0, 1))
	if list, err := New(0, []storageleveldbfilerange.File{{}}); !isZeroList(list) || err != storageleveldbfilerange.ErrUnconfigured {
		t.Fatalf("unconfigured file = %#v, %v", list, err)
	}
	wrongLevelDuplicate := file(t, 1, 1, internal([]byte("a"), 0, 1), internal([]byte("b"), 0, 1))
	if list, err := New(0, []storageleveldbfilerange.File{valid, wrongLevelDuplicate}); !isZeroList(list) || err != ErrWrongLevel {
		t.Fatalf("wrong level before duplicate = %#v, %v", list, err)
	}
	firstOverlap := file(t, 2, 1, internal([]byte("a"), 0, 1), internal([]byte("m"), 0, 1))
	secondOverlap := file(t, 2, 2, internal([]byte("b"), 0, 1), internal([]byte("z"), 0, 1))
	duplicate := file(t, 2, 1, internal([]byte("zz"), 0, 1), internal([]byte("zz"), 0, 1))
	if list, err := New(2, []storageleveldbfilerange.File{firstOverlap, secondOverlap, duplicate}); !isZeroList(list) || err != ErrDuplicateFileNumber {
		t.Fatalf("identity checks before overlap = %#v, %v", list, err)
	}
}

func TestSortsBySmallestThenNumberAndClonesInputSlice(t *testing.T) {
	point := internal([]byte("same"), 9, 1)
	files := []storageleveldbfilerange.File{
		file(t, 0, 9, point, point),
		file(t, 0, 2, point, point),
		file(t, 0, 4, internal([]byte("a"), 0, 0), internal([]byte("z"), 0, 0)),
	}
	list, err := New(0, files)
	if err != nil {
		t.Fatal(err)
	}
	files[0] = storageleveldbfilerange.File{}
	want := []uint64{4, 2, 9}
	for index, number := range want {
		got, ok := list.At(index)
		if !ok || fileNumber(got) != number {
			t.Fatalf("At(%d) = %d/%v, want %d", index, fileNumber(got), ok, number)
		}
	}
	if _, ok := list.At(list.Len()); ok {
		t.Fatal("position at length admitted")
	}
}

func TestLevelZeroAllowsOverlapAndHigherLevelsRequireStrictDisjointness(t *testing.T) {
	first := file(t, 0, 1, internal([]byte("a"), 5, 1), internal([]byte("m"), 0, 1))
	second := file(t, 0, 2, internal([]byte("m"), 0, 1), internal([]byte("z"), 0, 1))
	if list, err := New(0, []storageleveldbfilerange.File{second, first}); err != nil || list.Len() != 2 {
		t.Fatalf("level zero overlap = %#v, %v", list, err)
	}
	for _, level := range []uint32{1, 6} {
		left := file(t, level, 3, internal([]byte("a"), 5, 1), internal([]byte("m"), 0, 1))
		right := file(t, level, 4, internal([]byte("m"), 0, 1), internal([]byte("z"), 0, 1))
		if list, err := New(level, []storageleveldbfilerange.File{right, left}); !isZeroList(list) || err != ErrOverlappingFiles {
			t.Fatalf("level %d touching ranges = %#v, %v", level, list, err)
		}
		strictlyRight := file(t, level, 5, internal([]byte("n"), 0, 1), internal([]byte("z"), 0, 1))
		if list, err := New(level, []storageleveldbfilerange.File{strictlyRight, left}); err != nil || list.Len() != 2 {
			t.Fatalf("level %d disjoint ranges = %#v, %v", level, list, err)
		}
	}
}

func TestSameUserKeySequenceRangesCanBeDisjoint(t *testing.T) {
	// Higher sequence numbers sort first within one user key.
	high := file(t, 3, 1, internal([]byte("k"), 20, 1), internal([]byte("k"), 10, 1))
	low := file(t, 3, 2, internal([]byte("k"), 9, 1), internal([]byte("k"), 0, 1))
	if list, err := New(3, []storageleveldbfilerange.File{low, high}); err != nil || list.Len() != 2 {
		t.Fatalf("same-user disjoint ranges = %#v, %v", list, err)
	}
}

func TestAtEntriesRemainDetachedAndShareable(t *testing.T) {
	small := internal([]byte("a"), 3, 1)
	large := internal([]byte("z"), 0, 1)
	original := file(t, 1, 7, small, large)
	list, err := New(1, []storageleveldbfilerange.File{original})
	if err != nil {
		t.Fatal(err)
	}
	first, ok := list.At(0)
	if !ok {
		t.Fatal("missing admitted file")
	}
	entry := first.Entry()
	entry.Smallest[0] = 'q'
	entry.Largest[0] = 'b'
	second, _ := list.At(0)
	again := second.Entry()
	if again.Smallest[0] != 'a' || again.Largest[0] != 'z' {
		t.Fatal("Entry mutation changed the List's file")
	}
	var group sync.WaitGroup
	for worker := 0; worker < 16; worker++ {
		group.Add(1)
		go func() {
			defer group.Done()
			for i := 0; i < 50; i++ {
				item, ok := list.At(0)
				if !ok || fileNumber(item) != 7 {
					t.Errorf("concurrent At = %d/%v", fileNumber(item), ok)
					return
				}
			}
		}()
	}
	group.Wait()
}

func isZeroList(list List) bool {
	return !list.configured && list.level == 0 && list.files == nil
}

func FuzzLevelFiles(f *testing.F) {
	f.Add(uint32(0), []byte("abcdefgh"))
	f.Add(uint32(4), []byte{0xff, 0, 1, 2, 3, 4, 5, 6})
	f.Add(uint32(7), []byte("badlevel"))
	f.Fuzz(func(t *testing.T, level uint32, raw []byte) {
		if len(raw) > 64 {
			t.Skip()
		}
		if level > 6 {
			if list, err := New(level, nil); !isZeroList(list) || err != ErrLevel {
				t.Fatalf("invalid level New = %#v, %v", list, err)
			}
			return
		}
		files := make([]storageleveldbfilerange.File, 0, len(raw))
		for index, value := range raw {
			key := internal([]byte{value}, uint64(index), 1)
			files = append(files, file(t, level, uint64(index), key, key))
		}
		list, err := New(level, files)
		if err == ErrOverlappingFiles {
			t.Skip()
		}
		if err != nil {
			t.Fatal(err)
		}
		if list.Len() != len(files) {
			t.Fatalf("list length %d, want %d", list.Len(), len(files))
		}
		for index := 1; index < list.Len(); index++ {
			left, _ := list.At(index - 1)
			right, _ := list.At(index)
			order, err := storageleveldbfilerange.CompareSmallest(left, right)
			if err != nil || order > 0 {
				t.Fatalf("order at %d = %d, %v", index, order, err)
			}
		}
	})
}
