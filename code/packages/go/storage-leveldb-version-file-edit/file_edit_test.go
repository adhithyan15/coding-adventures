package storageleveldbversionfileedit

import (
	"bytes"
	"encoding/binary"
	"math"
	"slices"
	"testing"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

func internal(user []byte, sequence uint64, kind byte) []byte {
	key := make([]byte, len(user)+8)
	copy(key, user)
	binary.LittleEndian.PutUint64(key[len(user):], sequence<<8|uint64(kind))
	return key
}

func newFile(level uint32, number, size uint64, smallest, largest []byte) storageleveldbversionedit.NewFile {
	return storageleveldbversionedit.NewFile{Level: level, Number: number, FileSize: size, Smallest: smallest, Largest: largest}
}

func isZeroPatch(patch Patch) bool {
	return patch.deleted == nil && patch.added == nil
}

func TestDeletionPairsNormalizeAsUniqueLevelNumberSet(t *testing.T) {
	edit := storageleveldbversionedit.Edit{DeletedFiles: []storageleveldbversionedit.DeletedFile{
		{Level: 2, Number: math.MaxUint64},
		{Level: 0, Number: 8},
		{Level: 2, Number: 3},
		{Level: 2, Number: math.MaxUint64},
		{Level: 1, Number: 8},
	}}
	patch, err := Prepare(edit)
	if err != nil {
		t.Fatal(err)
	}
	want := []storageleveldbversionedit.DeletedFile{
		{Level: 0, Number: 8}, {Level: 1, Number: 8}, {Level: 2, Number: 3}, {Level: 2, Number: math.MaxUint64},
	}
	if got := patch.Deleted(); !slices.Equal(got, want) {
		t.Fatalf("Deleted = %#v, want %#v", got, want)
	}
	got := patch.Deleted()
	got[0].Level = 6
	if again := patch.Deleted(); !slices.Equal(again, want) {
		t.Fatalf("Deleted accessor aliases patch: %#v", again)
	}
}

func TestDeletionValidationPrecedesAllAdditionValidation(t *testing.T) {
	invalidAddition := newFile(9, 1, 0, []byte{1}, []byte{2})
	edit := storageleveldbversionedit.Edit{
		DeletedFiles: []storageleveldbversionedit.DeletedFile{{Level: 0, Number: 0}, {Level: 7, Number: 1}},
		NewFiles:     []storageleveldbversionedit.NewFile{invalidAddition},
	}
	if patch, err := Prepare(edit); !isZeroPatch(patch) || err != ErrDeletionLevel {
		t.Fatalf("deletion precedence = %#v, %v", patch, err)
	}
}

func TestAdditionErrorsPropagateExactlyAndRefuseWholePatch(t *testing.T) {
	valid := newFile(0, 1, 0, internal([]byte("a"), 0, 1), internal([]byte("z"), 0, 1))
	badSmallest := newFile(0, 2, 0, []byte{1}, []byte{2})
	if patch, err := Prepare(storageleveldbversionedit.Edit{NewFiles: []storageleveldbversionedit.NewFile{valid, badSmallest}}); !isZeroPatch(patch) || err != storageleveldbinternalkey.ErrTruncated {
		t.Fatalf("exact range refusal = %#v, %v", patch, err)
	}
	badInverted := newFile(0, 3, 0, internal([]byte("z"), 0, 1), internal([]byte("a"), 0, 1))
	if patch, err := Prepare(storageleveldbversionedit.Edit{NewFiles: []storageleveldbversionedit.NewFile{valid, badInverted}}); !isZeroPatch(patch) || err != storageleveldbfilerange.ErrInvertedRange {
		t.Fatalf("inverted refusal = %#v, %v", patch, err)
	}
}

func TestAdditionsPreserveOrderAndRepeatedObservations(t *testing.T) {
	first := newFile(3, math.MaxUint64, math.MaxUint64, internal([]byte("a"), 9, 1), internal([]byte("z"), 0, 0))
	second := newFile(0, 0, 0, internal([]byte{0, 0xff}, 2, 0), internal([]byte{0xff}, 0, 1))
	third := newFile(2, 11, 17, internal([]byte("middle"), 4, 1), internal([]byte("middle"), 4, 1))
	edit := storageleveldbversionedit.Edit{NewFiles: []storageleveldbversionedit.NewFile{first, second, first, third}}
	patch, err := Prepare(edit)
	if err != nil {
		t.Fatal(err)
	}
	added := patch.Added()
	if len(added) != 4 {
		t.Fatalf("Added length %d", len(added))
	}
	for index, want := range []storageleveldbversionedit.NewFile{first, second, first, third} {
		got := added[index].Entry()
		if got.Level != want.Level || got.Number != want.Number || got.FileSize != want.FileSize || !bytes.Equal(got.Smallest, want.Smallest) || !bytes.Equal(got.Largest, want.Largest) {
			t.Fatalf("addition %d = %#v, want %#v", index, got, want)
		}
	}
	added[0] = storageleveldbfilerange.File{}
	if got := patch.Added(); got[0].Entry().Number != math.MaxUint64 {
		t.Fatal("Added accessor exposed patch slice")
	}
}

func TestPatchOwnsInputBoundariesAndAccessorsAreDetached(t *testing.T) {
	small := internal([]byte("a"), 2, 1)
	large := internal([]byte("z"), 0, 1)
	edit := storageleveldbversionedit.Edit{
		DeletedFiles: []storageleveldbversionedit.DeletedFile{{Level: 1, Number: 4}},
		NewFiles:     []storageleveldbversionedit.NewFile{newFile(1, 5, 6, small, large)},
	}
	patch, err := Prepare(edit)
	if err != nil {
		t.Fatal(err)
	}
	small[0], large[0] = 'x', 'b'
	entry := patch.Added()[0].Entry()
	if entry.Smallest[0] != 'a' || entry.Largest[0] != 'z' {
		t.Fatal("patch retained caller-owned boundary buffers")
	}
	entry.Smallest[0], entry.Largest[0] = 'q', 'q'
	if again := patch.Added()[0].Entry(); again.Smallest[0] != 'a' || again.Largest[0] != 'z' {
		t.Fatal("Added File exposed patch boundary buffers")
	}
}

func TestEmptyPatchAccessorsAreNilAndPatchCopiesAreReadable(t *testing.T) {
	patch, err := Prepare(storageleveldbversionedit.Edit{})
	if err != nil {
		t.Fatal(err)
	}
	if patch.Deleted() != nil || patch.Added() != nil {
		t.Fatalf("empty accessors = %#v, %#v", patch.Deleted(), patch.Added())
	}
	copyOfPatch := patch
	if copyOfPatch.Deleted() != nil || copyOfPatch.Added() != nil {
		t.Fatal("empty copied patch changed")
	}
}

func FuzzPrepareFilePatch(f *testing.F) {
	f.Add([]byte{0, 1, 1, 2}, uint8(3))
	f.Add([]byte{255, 0, 255, 1}, uint8(0))
	f.Add([]byte{7}, uint8(1))
	f.Fuzz(func(t *testing.T, raw []byte, selectedLevel uint8) {
		if len(raw) > 128 {
			t.Skip()
		}
		level := uint32(selectedLevel % 8)
		edit := storageleveldbversionedit.Edit{}
		for index, value := range raw {
			edit.DeletedFiles = append(edit.DeletedFiles, storageleveldbversionedit.DeletedFile{Level: uint32(value % 8), Number: uint64(index % 17)})
			if level <= 6 {
				key := internal([]byte{value}, uint64(index), 1)
				edit.NewFiles = append(edit.NewFiles, newFile(level, uint64(index), uint64(value), key, key))
			}
		}
		patch, err := Prepare(edit)
		for _, deletion := range edit.DeletedFiles {
			if deletion.Level > 6 {
				if !isZeroPatch(patch) || err != ErrDeletionLevel {
					t.Fatalf("invalid deletion result = %#v, %v", patch, err)
				}
				return
			}
		}
		if err != nil {
			t.Fatal(err)
		}
		deleted := patch.Deleted()
		for index := 1; index < len(deleted); index++ {
			previous, current := deleted[index-1], deleted[index]
			if previous.Level > current.Level || previous.Level == current.Level && previous.Number >= current.Number {
				t.Fatalf("deletions not unique sorted: %#v", deleted)
			}
		}
	})
}
