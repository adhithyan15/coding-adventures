package storageleveldbfileversion

import (
	"encoding/binary"
	"math"
	"sync"
	"testing"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldblevelfiles "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-level-files"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

func internal(user []byte, sequence uint64, kind byte) []byte {
	key := make([]byte, len(user)+8)
	copy(key, user)
	binary.LittleEndian.PutUint64(key[len(user):], sequence<<8|uint64(kind))
	return key
}

func file(t *testing.T, level uint32, number uint64, key []byte) storageleveldbfilerange.File {
	t.Helper()
	result, err := storageleveldbfilerange.New(storageleveldbversionedit.NewFile{
		Level: level, Number: number, FileSize: number * 3, Smallest: key, Largest: key,
	})
	if err != nil {
		t.Fatal(err)
	}
	return result
}

func level(t *testing.T, number uint32, files ...storageleveldbfilerange.File) storageleveldblevelfiles.List {
	t.Helper()
	list, err := storageleveldblevelfiles.New(number, files)
	if err != nil {
		t.Fatal(err)
	}
	return list
}

func isZeroVersion(version Version) bool {
	if version.configured || version.byNumber != nil {
		return false
	}
	for _, list := range version.levels {
		if level, configured := list.Level(); configured || level != 0 || list.Len() != 0 {
			return false
		}
	}
	return true
}

func TestNilInputConfiguresSevenEmptyLevels(t *testing.T) {
	version, err := New(nil)
	if err != nil {
		t.Fatal(err)
	}
	for levelNumber := uint32(0); levelNumber <= 6; levelNumber++ {
		list, ok := version.Level(levelNumber)
		if !ok || list.Len() != 0 {
			t.Fatalf("Level(%d) = %#v, %v", levelNumber, list, ok)
		}
		if configuredLevel, configured := list.Level(); !configured || configuredLevel != levelNumber {
			t.Fatalf("list.Level() = %d/%v", configuredLevel, configured)
		}
	}
	if _, ok := version.Level(7); ok {
		t.Fatal("out-of-range level admitted")
	}
	if found, ok := version.Find(0); ok || found.Entry().Number != 0 {
		t.Fatalf("Find on empty version = %#v, %v", found, ok)
	}
}

func TestZeroVersionHasNoLevelsOrFiles(t *testing.T) {
	var version Version
	if _, ok := version.Level(0); ok {
		t.Fatal("zero Version exposed level zero")
	}
	if file, ok := version.Find(1); ok || file.Entry().Number != 0 {
		t.Fatalf("zero Find = %#v, %v", file, ok)
	}
}

func TestInputOrderLevelAssemblyAndNumberLookup(t *testing.T) {
	levelFour := level(t, 4,
		file(t, 4, 0, internal([]byte("a"), 8, 1)),
		file(t, 4, math.MaxUint64, internal([]byte("z"), 0, 0)),
	)
	levelZero := level(t, 0,
		file(t, 0, 17, internal([]byte{0, 0xff}, 3, 1)),
		file(t, 0, 19, internal([]byte{0xff}, 0, 1)),
	)
	inputs := []storageleveldblevelfiles.List{levelFour, levelZero}
	version, err := New(inputs)
	if err != nil {
		t.Fatal(err)
	}
	inputs[0] = storageleveldblevelfiles.List{}
	for _, number := range []uint64{0, 17, 19, math.MaxUint64} {
		found, ok := version.Find(number)
		if !ok || found.Entry().Number != number {
			t.Fatalf("Find(%d) = %#v, %v", number, found, ok)
		}
	}
	if _, ok := version.Find(99); ok {
		t.Fatal("missing number found")
	}
	zero, ok := version.Level(0)
	if !ok || zero.Len() != 2 {
		t.Fatalf("Level(0) = %#v, %v", zero, ok)
	}
	four, ok := version.Level(4)
	if !ok || four.Len() != 2 {
		t.Fatalf("Level(4) = %#v, %v", four, ok)
	}
	if list, ok := version.Level(1); !ok || list.Len() != 0 {
		t.Fatalf("omitted Level(1) = %#v, %v", list, ok)
	}
}

func TestInputRefusalPrecedenceAndZeroVersion(t *testing.T) {
	if version, err := New([]storageleveldblevelfiles.List{{}}); !isZeroVersion(version) || err != ErrUnconfiguredLevel {
		t.Fatalf("unconfigured input = %#v, %v", version, err)
	}
	one := level(t, 0, file(t, 0, 1, internal([]byte("a"), 0, 1)))
	if version, err := New([]storageleveldblevelfiles.List{one, one}); !isZeroVersion(version) || err != ErrDuplicateLevel {
		t.Fatalf("duplicate level = %#v, %v", version, err)
	}
	alsoOne := level(t, 1, file(t, 1, 1, internal([]byte("z"), 0, 1)))
	if version, err := New([]storageleveldblevelfiles.List{one, alsoOne}); !isZeroVersion(version) || err != ErrDuplicateFileNumber {
		t.Fatalf("duplicate live number = %#v, %v", version, err)
	}
}

func TestDifferentLevelsMayShareNumberOnlyAfterOldNotPresent(t *testing.T) {
	old := level(t, 2, file(t, 2, 8, internal([]byte("a"), 1, 1)))
	moved := level(t, 5, file(t, 5, 8, internal([]byte("z"), 0, 1)))
	if version, err := New([]storageleveldblevelfiles.List{old, moved}); !isZeroVersion(version) || err != ErrDuplicateFileNumber {
		t.Fatalf("two active copies = %#v, %v", version, err)
	}
	version, err := New([]storageleveldblevelfiles.List{moved})
	if err != nil {
		t.Fatal(err)
	}
	if got, ok := version.Find(8); !ok || got.Entry().Level != 5 {
		t.Fatalf("moved live file = %#v, %v", got, ok)
	}
}

func TestReturnedSnapshotsAreDetachedAndConcurrentReaders(t *testing.T) {
	original := file(t, 1, 12, internal([]byte("key"), 4, 1))
	list := level(t, 1, original)
	version, err := New([]storageleveldblevelfiles.List{list})
	if err != nil {
		t.Fatal(err)
	}
	levelCopy, ok := version.Level(1)
	if !ok {
		t.Fatal("missing level")
	}
	fileCopy, ok := levelCopy.At(0)
	if !ok {
		t.Fatal("missing file")
	}
	entry := fileCopy.Entry()
	entry.Smallest[0] = 'x'
	if found, ok := version.Find(12); !ok || found.Entry().Smallest[0] != 'k' {
		t.Fatal("returned data changed version-owned file")
	}
	var group sync.WaitGroup
	for worker := 0; worker < 24; worker++ {
		group.Add(1)
		go func() {
			defer group.Done()
			for i := 0; i < 100; i++ {
				list, ok := version.Level(1)
				if !ok || list.Len() != 1 {
					t.Errorf("concurrent Level = %#v, %v", list, ok)
					return
				}
				found, ok := version.Find(12)
				if !ok || found.Entry().Smallest[0] != 'k' {
					t.Errorf("concurrent Find = %#v, %v", found, ok)
					return
				}
			}
		}()
	}
	group.Wait()
}

func FuzzAssembleFileVersion(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 4, 5, 6})
	f.Add([]byte{6, 4, 2, 0, 1, 3, 5})
	f.Add([]byte{255, 0, 1})
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 64 {
			t.Skip()
		}
		seenLevels := [7]bool{}
		levels := make([]storageleveldblevelfiles.List, 0, 7)
		for index, value := range raw {
			levelNumber := uint32(value % 7)
			if seenLevels[levelNumber] {
				continue
			}
			seenLevels[levelNumber] = true
			key := internal([]byte{value}, uint64(index), 1)
			levels = append(levels, level(t, levelNumber, file(t, levelNumber, uint64(index)+1, key)))
		}
		version, err := New(levels)
		if err != nil {
			t.Fatal(err)
		}
		if len(raw) == 0 {
			for number := uint64(1); number <= 6; number++ {
				if _, ok := version.Find(number); ok {
					t.Fatalf("empty version found number %d", number)
				}
			}
		}
		for _, list := range levels {
			levelNumber, _ := list.Level()
			admitted, ok := version.Level(levelNumber)
			if !ok || admitted.Len() != list.Len() {
				t.Fatalf("level %d missing or changed", levelNumber)
			}
			for position := 0; position < admitted.Len(); position++ {
				entry, _ := admitted.At(position)
				if _, found := version.Find(entry.Entry().Number); !found {
					t.Fatalf("number %d absent from index", entry.Entry().Number)
				}
			}
		}
	})
}
