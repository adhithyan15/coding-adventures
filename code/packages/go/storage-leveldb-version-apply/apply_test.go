package storageleveldbversionapply

import (
	"bytes"
	"encoding/binary"
	"math"
	"reflect"
	"sync"
	"testing"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbfileversion "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-version"
	storageleveldblevelfiles "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-level-files"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbversionfileedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-file-edit"
)

func internal(user []byte, sequence uint64, kind byte) []byte {
	key := make([]byte, len(user)+8)
	copy(key, user)
	binary.LittleEndian.PutUint64(key[len(user):], sequence<<8|uint64(kind))
	return key
}

func makeFile(t *testing.T, level uint32, number, size uint64, small, large []byte) storageleveldbfilerange.File {
	t.Helper()
	file, err := storageleveldbfilerange.New(storageleveldbversionedit.NewFile{
		Level: level, Number: number, FileSize: size, Smallest: small, Largest: large,
	})
	if err != nil {
		t.Fatal(err)
	}
	return file
}

func makeVersion(t *testing.T, files ...storageleveldbfilerange.File) storageleveldbfileversion.Version {
	t.Helper()
	byLevel := [7][]storageleveldbfilerange.File{}
	for _, file := range files {
		metadata, ok := file.Metadata()
		if !ok {
			t.Fatal("test fixture contains unconfigured file")
		}
		byLevel[metadata.Level] = append(byLevel[metadata.Level], file)
	}
	lists := make([]storageleveldblevelfiles.List, 0, 7)
	for level := uint32(0); level < 7; level++ {
		list, err := storageleveldblevelfiles.New(level, byLevel[level])
		if err != nil {
			t.Fatalf("level %d: %v", level, err)
		}
		lists = append(lists, list)
	}
	version, err := storageleveldbfileversion.New(lists)
	if err != nil {
		t.Fatal(err)
	}
	return version
}

func prepare(t *testing.T, deletions []storageleveldbversionedit.DeletedFile, additions ...storageleveldbversionedit.NewFile) storageleveldbversionfileedit.Patch {
	t.Helper()
	patch, err := storageleveldbversionfileedit.Prepare(storageleveldbversionedit.Edit{DeletedFiles: deletions, NewFiles: additions})
	if err != nil {
		t.Fatal(err)
	}
	return patch
}

func view(version storageleveldbfileversion.Version) map[uint64]storageleveldbversionedit.NewFile {
	files := make(map[uint64]storageleveldbversionedit.NewFile)
	for level := uint32(0); level < 7; level++ {
		list, ok := version.Level(level)
		if !ok {
			continue
		}
		for index := 0; index < list.Len(); index++ {
			file, _ := list.At(index)
			entry := file.Entry()
			files[entry.Number] = entry
		}
	}
	return files
}

func assertBaseUnchanged(t *testing.T, base, got storageleveldbfileversion.Version) {
	t.Helper()
	if !reflect.DeepEqual(view(base), view(got)) {
		t.Fatalf("refusal changed base: before %#v after %#v", view(base), view(got))
	}
}

func TestUnconfiguredAndEmptyPatches(t *testing.T) {
	empty := prepare(t, nil)
	if got, err := Apply(storageleveldbfileversion.Version{}, empty); !isUnconfigured(got) || err != ErrUnconfiguredBase {
		t.Fatalf("zero base = %#v, %v", got, err)
	}
	base := makeVersion(t, makeFile(t, 0, 1, 2, internal([]byte("a"), 1, 1), internal([]byte("z"), 0, 1)))
	for _, patch := range []storageleveldbversionfileedit.Patch{{}, empty} {
		got, err := Apply(base, patch)
		if err != nil || !reflect.DeepEqual(view(got), view(base)) {
			t.Fatalf("empty patch = %#v, %v", view(got), err)
		}
	}
}

func TestExactDeletesAndNewFiles(t *testing.T) {
	oldZero := makeFile(t, 0, 1, 4, internal([]byte("a"), 4, 1), internal([]byte("m"), 0, 1))
	oldOne := makeFile(t, 1, 2, 8, internal([]byte("z"), 8, 1), internal([]byte("z"), 8, 1))
	base := makeVersion(t, oldZero, oldOne)
	newFile := storageleveldbversionedit.NewFile{Level: 0, Number: 3, FileSize: math.MaxUint64, Smallest: internal([]byte("n"), 0, 1), Largest: internal([]byte("x"), 0, 1)}
	patch := prepare(t, []storageleveldbversionedit.DeletedFile{{Level: 0, Number: 1}, {Level: 6, Number: 99}}, newFile)
	updated, err := Apply(base, patch)
	if err != nil {
		t.Fatal(err)
	}
	if _, ok := updated.Find(1); ok {
		t.Fatal("exactly deleted file remains live")
	}
	for _, number := range []uint64{2, 3} {
		if _, ok := updated.Find(number); !ok {
			t.Fatalf("expected live file %d", number)
		}
	}
	assertBaseUnchanged(t, base, base)
}

func TestCrossLevelMoveRequiresExactOriginalData(t *testing.T) {
	small := internal([]byte{0, 0xff, 'k'}, 7, 1)
	large := internal([]byte("z"), 0, 0)
	original := makeFile(t, 1, math.MaxUint64, 123, small, large)
	base := makeVersion(t, original)
	movedEntry := storageleveldbversionedit.NewFile{Level: 4, Number: math.MaxUint64, FileSize: 123, Smallest: bytes.Clone(small), Largest: bytes.Clone(large)}
	updated, err := Apply(base, prepare(t, []storageleveldbversionedit.DeletedFile{{Level: 1, Number: math.MaxUint64}}, movedEntry))
	if err != nil {
		t.Fatal(err)
	}
	if list, _ := updated.Level(1); list.Len() != 0 {
		t.Fatalf("old level retained moved file: %d", list.Len())
	}
	moved, ok := updated.Find(math.MaxUint64)
	if !ok || moved.Entry().Level != 4 || moved.Entry().FileSize != 123 {
		t.Fatalf("moved file = %#v, %v", moved.Entry(), ok)
	}
	if old, ok := base.Find(math.MaxUint64); !ok || old.Entry().Level != 1 {
		t.Fatal("applying move modified original version")
	}
}

func TestSameLevelReuseAndChangedMovesRefuseAtomically(t *testing.T) {
	small := internal([]byte("a"), 3, 1)
	large := internal([]byte("z"), 0, 1)
	original := makeFile(t, 2, 7, 11, small, large)
	base := makeVersion(t, original)
	for _, test := range []struct {
		name  string
		entry storageleveldbversionedit.NewFile
		want  error
	}{
		{"same level", storageleveldbversionedit.NewFile{Level: 2, Number: 7, FileSize: 11, Smallest: small, Largest: large}, ErrSameLevelFileReuse},
		{"changed size", storageleveldbversionedit.NewFile{Level: 3, Number: 7, FileSize: 12, Smallest: small, Largest: large}, ErrInvalidFileMove},
		{"changed boundary", storageleveldbversionedit.NewFile{Level: 3, Number: 7, FileSize: 11, Smallest: internal([]byte("b"), 3, 1), Largest: large}, ErrInvalidFileMove},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Apply(base, prepare(t, []storageleveldbversionedit.DeletedFile{{Level: 2, Number: 7}}, test.entry))
			if err != test.want {
				t.Fatalf("Apply error = %v, want %v", err, test.want)
			}
			assertBaseUnchanged(t, base, got)
		})
	}
}

func TestDuplicateLiveAndRepeatedAdditionsRefuse(t *testing.T) {
	base := makeVersion(t, makeFile(t, 0, 1, 1, internal([]byte("a"), 0, 1), internal([]byte("a"), 0, 1)))
	for _, patch := range []storageleveldbversionfileedit.Patch{
		prepare(t, nil, storageleveldbversionedit.NewFile{Level: 1, Number: 1, FileSize: 1, Smallest: internal([]byte("b"), 0, 1), Largest: internal([]byte("b"), 0, 1)}),
		prepare(t, nil,
			storageleveldbversionedit.NewFile{Level: 1, Number: 3, FileSize: 1, Smallest: internal([]byte("b"), 0, 1), Largest: internal([]byte("b"), 0, 1)},
			storageleveldbversionedit.NewFile{Level: 2, Number: 3, FileSize: 2, Smallest: internal([]byte("c"), 0, 1), Largest: internal([]byte("c"), 0, 1)},
		),
		prepare(t, []storageleveldbversionedit.DeletedFile{{Level: 1, Number: 1}}, storageleveldbversionedit.NewFile{Level: 2, Number: 1, FileSize: 1, Smallest: internal([]byte("a"), 0, 1), Largest: internal([]byte("a"), 0, 1)}),
	} {
		got, err := Apply(base, patch)
		if err != ErrDuplicateLiveFile {
			t.Fatalf("duplicate live result = %v", err)
		}
		assertBaseUnchanged(t, base, got)
	}
}

func TestLateUpperLevelOverlapReturnsOriginalBase(t *testing.T) {
	base := makeVersion(t, makeFile(t, 3, 10, 1, internal([]byte("a"), 4, 1), internal([]byte("m"), 0, 1)))
	patch := prepare(t, nil, storageleveldbversionedit.NewFile{Level: 3, Number: 11, FileSize: 1, Smallest: internal([]byte("m"), 0, 1), Largest: internal([]byte("z"), 0, 1)})
	got, err := Apply(base, patch)
	if err != storageleveldblevelfiles.ErrOverlappingFiles {
		t.Fatalf("late overlap = %v", err)
	}
	assertBaseUnchanged(t, base, got)
}

func TestSimultaneousCrossLevelMovesAndUnmatchedDelete(t *testing.T) {
	firstSmall, firstLarge := internal([]byte("a"), 4, 1), internal([]byte("b"), 0, 1)
	secondSmall, secondLarge := internal([]byte("y"), 7, 1), internal([]byte("z"), 0, 1)
	base := makeVersion(t,
		makeFile(t, 0, 1, 10, firstSmall, firstLarge),
		makeFile(t, 1, 2, 20, secondSmall, secondLarge),
	)
	patch := prepare(t, []storageleveldbversionedit.DeletedFile{{Level: 0, Number: 1}, {Level: 1, Number: 2}, {Level: 5, Number: 99}},
		storageleveldbversionedit.NewFile{Level: 3, Number: 1, FileSize: 10, Smallest: firstSmall, Largest: firstLarge},
		storageleveldbversionedit.NewFile{Level: 4, Number: 2, FileSize: 20, Smallest: secondSmall, Largest: secondLarge},
	)
	updated, err := Apply(base, patch)
	if err != nil {
		t.Fatal(err)
	}
	for number, level := range map[uint64]uint32{1: 3, 2: 4} {
		file, ok := updated.Find(number)
		if !ok || file.Entry().Level != level {
			t.Fatalf("moved %d = %#v, %v", number, file.Entry(), ok)
		}
	}
}

func TestOldAndNewVersionsRemainIndependentlyReadable(t *testing.T) {
	small, large := internal([]byte("a"), 2, 1), internal([]byte("z"), 0, 1)
	base := makeVersion(t, makeFile(t, 0, 12, 8, small, large))
	patch := prepare(t, []storageleveldbversionedit.DeletedFile{{Level: 0, Number: 12}},
		storageleveldbversionedit.NewFile{Level: 4, Number: 12, FileSize: 8, Smallest: small, Largest: large})
	updated, err := Apply(base, patch)
	if err != nil {
		t.Fatal(err)
	}
	var group sync.WaitGroup
	for worker := 0; worker < 16; worker++ {
		group.Add(1)
		go func() {
			defer group.Done()
			for i := 0; i < 50; i++ {
				old, oldOK := base.Find(12)
				current, currentOK := updated.Find(12)
				if !oldOK || old.Entry().Level != 0 || !currentOK || current.Entry().Level != 4 {
					t.Errorf("old/new observations = %v/%#v, %v/%#v", oldOK, old.Entry(), currentOK, current.Entry())
					return
				}
			}
		}()
	}
	group.Wait()
}

func isUnconfigured(version storageleveldbfileversion.Version) bool {
	_, ok := version.Level(0)
	return !ok
}

func FuzzApplyVersionPatch(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3})
	f.Add([]byte{255, 0, 255})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 48 {
			t.Skip()
		}
		baseFiles := make([]storageleveldbfilerange.File, 0, len(raw))
		deletions := make([]storageleveldbversionedit.DeletedFile, 0, len(raw))
		for index, value := range raw {
			level := uint32(index % 7)
			key := internal([]byte{value}, uint64(index), 1)
			baseFiles = append(baseFiles, makeFile(t, level, uint64(index+1), uint64(value), key, key))
			if value&1 != 0 {
				deletions = append(deletions, storageleveldbversionedit.DeletedFile{Level: level, Number: uint64(index + 1)})
			}
		}
		base := makeVersion(t, baseFiles...)
		patch := prepare(t, deletions)
		updated, err := Apply(base, patch)
		if err != nil {
			t.Fatal(err)
		}
		for index, value := range raw {
			_, found := updated.Find(uint64(index + 1))
			if value&1 == 0 && !found || value&1 != 0 && found {
				t.Fatalf("number %d presence=%v disagrees with deletion bit %d", index+1, found, value&1)
			}
		}
	})
}
