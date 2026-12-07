package storageleveldbversionrecovery

import (
	"bytes"
	"reflect"
	"sync"
	"testing"

	storageleveldbinternalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-internal-key"
	storageleveldblevelfiles "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-level-files"
	storageleveldbversionapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-apply"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbversionfileedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-file-edit"
	storageleveldbversionscalars "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars"
)

func TestFinishDelegatesMissingFieldPrecedenceAndIsNonConsuming(t *testing.T) {
	var zero State
	if got, err := zero.Apply(storageleveldbversionedit.Edit{}); err != storageleveldbversionscalars.ErrUnconfigured || !reflect.DeepEqual(got, zero) {
		t.Fatalf("zero State Apply = %#v, %v", got, err)
	}
	if got, err := zero.Finish(); err != storageleveldbversionscalars.ErrUnconfigured || !reflect.DeepEqual(got, Snapshot{}) {
		t.Fatalf("zero State Finish = %#v, %v", got, err)
	}

	state := New("cmp")
	unchanged, err := state.Apply(storageleveldbversionedit.Edit{})
	if err != nil || !reflect.DeepEqual(unchanged, state) {
		t.Fatalf("empty configured Apply = %#v, %v", unchanged, err)
	}
	if snapshot, err := state.Finish(); err != storageleveldbversionscalars.ErrMissingNextFileNumber || !reflect.DeepEqual(snapshot, Snapshot{}) {
		t.Fatalf("empty Finish = %#v, %v", snapshot, err)
	}

	state = apply(t, state, storageleveldbversionedit.Edit{NextFileNumber: optional(100)})
	if snapshot, err := state.Finish(); err != storageleveldbversionscalars.ErrMissingLogNumber || !reflect.DeepEqual(snapshot, Snapshot{}) {
		t.Fatalf("missing log Finish = %#v, %v", snapshot, err)
	}
	state = apply(t, state, storageleveldbversionedit.Edit{LogNumber: optional(4)})
	if snapshot, err := state.Finish(); err != storageleveldbversionscalars.ErrMissingLastSequence || !reflect.DeepEqual(snapshot, Snapshot{}) {
		t.Fatalf("missing sequence Finish = %#v, %v", snapshot, err)
	}
	state = apply(t, state, storageleveldbversionedit.Edit{LastSequence: optional(77)})
	state = apply(t, state, storageleveldbversionedit.Edit{})
	first, err := state.Finish()
	if err != nil || first.Counters != (storageleveldbversionscalars.Counters{NextFileNumber: 100, LogNumber: 4, LastSequence: 77}) {
		t.Fatalf("complete Finish = %#v, %v", first, err)
	}
	second, err := state.Finish()
	if err != nil || !reflect.DeepEqual(first, second) {
		t.Fatalf("Finish consumed state: %#v then %#v, %v", first, second, err)
	}
}

func TestApplyComposesCountersFilesAndCompactionPointers(t *testing.T) {
	state := New("cmp")
	edit := completeEdit("cmp")
	edit.PrevLogNumber = storageleveldbversionedit.OptionalNumber{Present: true, Value: 12}
	edit.CompactPointers = []storageleveldbversionedit.CompactPointer{
		{Level: 3, Key: internal("old", 8, storageleveldbinternalkey.Value)},
		{Level: 1, Key: internal("one", 7, storageleveldbinternalkey.Deletion)},
		{Level: 3, Key: internal("new", 9, storageleveldbinternalkey.Value)},
	}
	edit.NewFiles = []storageleveldbversionedit.NewFile{
		newFile(0, 20, "a", "z", 200),
		newFile(2, 22, "x", "x", 220),
	}
	state = apply(t, state, edit)
	snapshot, err := state.Finish()
	if err != nil {
		t.Fatal(err)
	}
	if snapshot.Counters != (storageleveldbversionscalars.Counters{
		NextFileNumber: 100, LogNumber: 4, PrevLogNumber: 12, LastSequence: 77,
	}) {
		t.Fatalf("raw scalar snapshot = %#v", snapshot.Counters)
	}
	for level, number := range map[uint32]uint64{0: 20, 2: 22} {
		file, ok := snapshot.Files.Find(number)
		metadata, configured := file.Metadata()
		if !ok || !configured || metadata.Level != level {
			t.Fatalf("file %d at level %d = %#v/%v", number, level, metadata, ok)
		}
	}
	if _, ok := snapshot.Files.Find(999); ok {
		t.Fatal("unexpected live file")
	}
	if key, ok := snapshot.CompactionPointers.At(3); !ok || !bytes.Equal(key, internal("new", 9, storageleveldbinternalkey.Value)) {
		t.Fatalf("level 3 pointer = %x, %v", key, ok)
	}
	if key, ok := snapshot.CompactionPointers.At(1); !ok || !bytes.Equal(key, internal("one", 7, storageleveldbinternalkey.Deletion)) {
		t.Fatalf("level 1 pointer = %x, %v", key, ok)
	}
}

func TestCrossLevelMovesAndAtomicFileReplacement(t *testing.T) {
	state := apply(t, New("cmp"), completeEdit("cmp", newFile(0, 7, "m", "n", 70)))
	move := storageleveldbversionedit.Edit{
		DeletedFiles: []storageleveldbversionedit.DeletedFile{{Level: 0, Number: 7}},
		NewFiles:     []storageleveldbversionedit.NewFile{newFile(2, 7, "m", "n", 70)},
	}
	state = apply(t, state, move)
	snapshot, err := state.Finish()
	if err != nil {
		t.Fatal(err)
	}
	if file, ok := snapshot.Files.Find(7); !ok {
		t.Fatal("moved file is absent")
	} else if metadata, _ := file.Metadata(); metadata.Level != 2 {
		t.Fatalf("moved file level = %d, want 2", metadata.Level)
	}
	if list, ok := snapshot.Files.Level(0); !ok || list.Len() != 0 {
		t.Fatalf("old level retains moved file: %#v, %v", list, ok)
	}

	replacement := storageleveldbversionedit.Edit{
		DeletedFiles: []storageleveldbversionedit.DeletedFile{{Level: 2, Number: 7}},
		NewFiles:     []storageleveldbversionedit.NewFile{newFile(2, 8, "m", "n", 80)},
	}
	state = apply(t, state, replacement)
	snapshot, err = state.Finish()
	if err != nil {
		t.Fatal(err)
	}
	if _, ok := snapshot.Files.Find(7); ok {
		t.Fatal("replaced file remains live")
	}
	if file, ok := snapshot.Files.Find(8); !ok {
		t.Fatal("replacement file missing")
	} else if metadata, _ := file.Metadata(); metadata.Level != 2 {
		t.Fatalf("replacement level = %d", metadata.Level)
	}
}

func TestMixedFailurePrecedenceAcrossRecoveryStages(t *testing.T) {
	t.Run("scalars before patch", func(t *testing.T) {
		state := New("cmp")
		edit := storageleveldbversionedit.Edit{
			Comparator:      storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("other")},
			DeletedFiles:    []storageleveldbversionedit.DeletedFile{{Level: 7, Number: 1}},
			CompactPointers: []storageleveldbversionedit.CompactPointer{{Level: 7, Key: []byte{1}}},
		}
		got, err := state.Apply(edit)
		if err != storageleveldbversionscalars.ErrComparatorMismatch || !reflect.DeepEqual(got, state) {
			t.Fatalf("scalar precedence = %#v, %v", got, err)
		}
	})
	t.Run("patch preparation before file apply and pointers", func(t *testing.T) {
		state := New("cmp")
		edit := completeEdit("cmp")
		edit.DeletedFiles = []storageleveldbversionedit.DeletedFile{{Level: 7, Number: 2}}
		edit.NewFiles = []storageleveldbversionedit.NewFile{{Level: 7}}
		edit.CompactPointers = []storageleveldbversionedit.CompactPointer{{Level: 7, Key: []byte{1}}}
		got, err := state.Apply(edit)
		if err != storageleveldbversionfileedit.ErrDeletionLevel || !reflect.DeepEqual(got, state) {
			t.Fatalf("patch preparation precedence = %#v, %v", got, err)
		}
	})
	t.Run("file apply before pointers", func(t *testing.T) {
		state := apply(t, New("cmp"), completeEdit("cmp", newFile(0, 3, "a", "b", 30)))
		edit := storageleveldbversionedit.Edit{
			NewFiles:        []storageleveldbversionedit.NewFile{newFile(0, 3, "a", "b", 30)},
			CompactPointers: []storageleveldbversionedit.CompactPointer{{Level: 2, Key: []byte{1}}},
		}
		got, err := state.Apply(edit)
		if err != storageleveldbversionapply.ErrDuplicateLiveFile || !reflect.DeepEqual(got, state) {
			t.Fatalf("file application precedence = %#v, %v", got, err)
		}
	})
}

func TestLatePointerRefusalDoesNotPublishEarlierLocalChanges(t *testing.T) {
	baseEdit := completeEdit("cmp", newFile(0, 7, "m", "n", 70))
	baseEdit.CompactPointers = []storageleveldbversionedit.CompactPointer{{Level: 4, Key: internal("base", 1, storageleveldbinternalkey.Value)}}
	base := apply(t, New("cmp"), baseEdit)
	before, err := base.Finish()
	if err != nil {
		t.Fatal(err)
	}

	edit := storageleveldbversionedit.Edit{
		NextFileNumber: optional(999),
		DeletedFiles:   []storageleveldbversionedit.DeletedFile{{Level: 0, Number: 7}},
		NewFiles:       []storageleveldbversionedit.NewFile{newFile(1, 8, "m", "n", 80)},
		CompactPointers: []storageleveldbversionedit.CompactPointer{
			{Level: 2, Key: internal("temporary", 2, storageleveldbinternalkey.Value)},
			{Level: 3, Key: []byte{1}},
		},
	}
	got, err := base.Apply(edit)
	if err != storageleveldbinternalkey.ErrTruncated || !reflect.DeepEqual(got, base) {
		t.Fatalf("late pointer refusal = %#v, %v", got, err)
	}
	after, err := got.Finish()
	if err != nil || !reflect.DeepEqual(after, before) {
		t.Fatalf("refusal exposed earlier file/scalar changes: %#v, %v", after, err)
	}
	if key, ok := after.CompactionPointers.At(2); key != nil || ok {
		t.Fatalf("earlier local pointer escaped: %x, %v", key, ok)
	}
}

func TestEveryEditMustLeaveValidPerEditFileVersion(t *testing.T) {
	state := apply(t, New("cmp"), completeEdit("cmp"))
	history := []storageleveldbversionedit.Edit{
		{NewFiles: []storageleveldbversionedit.NewFile{newFile(1, 1, "a", "z", 10)}},
		{NewFiles: []storageleveldbversionedit.NewFile{newFile(1, 2, "m", "q", 20)}},
		{DeletedFiles: []storageleveldbversionedit.DeletedFile{{Level: 1, Number: 1}}},
	}
	state, err := state.Apply(history[0])
	if err != nil {
		t.Fatal(err)
	}
	beforeSecond, err := state.Finish()
	if err != nil {
		t.Fatal(err)
	}
	got, err := state.Apply(history[1])
	if err != storageleveldblevelfiles.ErrOverlappingFiles || !reflect.DeepEqual(got, state) {
		t.Fatalf("overlapping prefix edit was not refused atomically: %#v, %v", got, err)
	}
	unchanged, err := got.Finish()
	if err != nil || !reflect.DeepEqual(unchanged, beforeSecond) {
		t.Fatalf("later repair edit would not leave the prior snapshot intact: %#v, %v", unchanged, err)
	}
	if got, err := state.Apply(history[2]); err != nil {
		t.Fatalf("later delete is valid when considered independently: %v", err)
	} else if snapshot, err := got.Finish(); err != nil {
		t.Fatalf("later independent delete Finish: %v", err)
	} else if list, ok := snapshot.Files.Level(1); !ok || list.Len() != 0 {
		t.Fatalf("later independent delete left files: %#v, %v", list, ok)
	}
}

func TestBranchesAndReturnedSnapshotBytesAreIndependent(t *testing.T) {
	fileInput := newFile(0, 1, "a", "a", 10)
	state := apply(t, New("cmp"), completeEdit("cmp", fileInput))
	fileInput.Smallest[0] ^= 0xff
	stored, err := state.Finish()
	if err != nil {
		t.Fatal(err)
	}
	file, ok := stored.Files.Find(1)
	if !ok || !bytes.Equal(file.Entry().Smallest, internal("a", 5, storageleveldbinternalkey.Value)) {
		t.Fatal("caller mutation changed retained file boundary")
	}
	branchA := apply(t, state, storageleveldbversionedit.Edit{NextFileNumber: optional(200)})
	branchB := apply(t, state, storageleveldbversionedit.Edit{LastSequence: optional(500)})
	editKey := internal("pointer", 6, storageleveldbinternalkey.Value)
	branchA = apply(t, branchA, storageleveldbversionedit.Edit{
		CompactPointers: []storageleveldbversionedit.CompactPointer{{Level: 6, Key: editKey}},
	})
	editKey[0] ^= 0xff

	snapshotA, err := branchA.Finish()
	if err != nil {
		t.Fatal(err)
	}
	snapshotB, err := branchB.Finish()
	if err != nil {
		t.Fatal(err)
	}
	if snapshotA.Counters.NextFileNumber != 200 || snapshotA.Counters.LastSequence != 77 {
		t.Fatalf("branch A counters = %#v", snapshotA.Counters)
	}
	if snapshotB.Counters.NextFileNumber != 100 || snapshotB.Counters.LastSequence != 500 {
		t.Fatalf("branch B counters = %#v", snapshotB.Counters)
	}
	file, ok = snapshotA.Files.Find(1)
	if !ok {
		t.Fatal("retained file missing")
	}
	entry := file.Entry()
	entry.Smallest[0] ^= 0xff
	if retained, _ := snapshotA.Files.Find(1); !bytes.Equal(retained.Entry().Smallest, internal("a", 5, storageleveldbinternalkey.Value)) {
		t.Fatal("snapshot file accessor exposed internal boundary")
	}
	returned, ok := snapshotA.CompactionPointers.At(6)
	if !ok {
		t.Fatal("branch A pointer missing")
	}
	returned[0] ^= 0xff
	retained, err := branchA.Finish()
	if err != nil {
		t.Fatal(err)
	}
	key, ok := retained.CompactionPointers.At(6)
	if !ok || !bytes.Equal(key, internal("pointer", 6, storageleveldbinternalkey.Value)) {
		t.Fatal("caller mutation changed retained branch")
	}
}

func TestParallelBranchesAndReaders(t *testing.T) {
	base := apply(t, New("cmp"), completeEdit("cmp", newFile(0, 1, "a", "a", 10)))
	var wait sync.WaitGroup
	for worker := 0; worker < 12; worker++ {
		wait.Add(1)
		go func(index uint64) {
			defer wait.Done()
			for iteration := 0; iteration < 40; iteration++ {
				branch, err := base.Apply(storageleveldbversionedit.Edit{LastSequence: optional(index*100 + uint64(iteration))})
				if err != nil {
					t.Errorf("branch Apply: %v", err)
					return
				}
				snapshot, err := branch.Finish()
				if err != nil || snapshot.Counters.LastSequence != index*100+uint64(iteration) {
					t.Errorf("branch Finish = %#v, %v", snapshot, err)
					return
				}
			}
		}(uint64(worker + 1))
	}
	wait.Wait()
}

func FuzzApplyVersionRecovery(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 2, 3}, bytes.Repeat([]byte{0xff}, 24)} {
		f.Add(seed, uint8(1))
	}
	f.Fuzz(func(t *testing.T, raw []byte, levelByte uint8) {
		if len(raw) > 4096 {
			t.Skip()
		}
		state := New("cmp")
		edit := storageleveldbversionedit.Edit{
			Comparator:      storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("cmp")},
			NextFileNumber:  storageleveldbversionedit.OptionalNumber{Present: true, Value: 10},
			LogNumber:       storageleveldbversionedit.OptionalNumber{Present: true, Value: 2},
			LastSequence:    storageleveldbversionedit.OptionalNumber{Present: true, Value: 3},
			CompactPointers: []storageleveldbversionedit.CompactPointer{{Level: uint32(levelByte % 9), Key: raw}},
		}
		before := bytes.Clone(raw)
		next, err := state.Apply(edit)
		if !bytes.Equal(raw, before) {
			t.Fatal("Apply changed input bytes")
		}
		if err != nil {
			if !reflect.DeepEqual(next, state) {
				t.Fatalf("refusal changed state: %#v, %v", next, err)
			}
			return
		}
		if _, finishErr := next.Finish(); finishErr != nil {
			t.Fatalf("fully populated edit failed Finish: %v", finishErr)
		}
	})
}

func apply(t *testing.T, state State, edit storageleveldbversionedit.Edit) State {
	t.Helper()
	result, err := state.Apply(edit)
	if err != nil {
		t.Fatal(err)
	}
	return result
}

func completeEdit(comparator string, files ...storageleveldbversionedit.NewFile) storageleveldbversionedit.Edit {
	return storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte(comparator)},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 100},
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 4},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 77},
		NewFiles:       files,
	}
}

func optional(value uint64) storageleveldbversionedit.OptionalNumber {
	return storageleveldbversionedit.OptionalNumber{Present: true, Value: value}
}

func newFile(level uint32, number uint64, smallest, largest string, size uint64) storageleveldbversionedit.NewFile {
	return storageleveldbversionedit.NewFile{
		Level: level, Number: number, FileSize: size,
		Smallest: internal(smallest, 5, storageleveldbinternalkey.Value),
		Largest:  internal(largest, 1, storageleveldbinternalkey.Value),
	}
}

func internal(user string, sequence uint64, kind storageleveldbinternalkey.Kind) []byte {
	wire, err := storageleveldbinternalkey.Encode(storageleveldbinternalkey.Key{UserKey: []byte(user), Sequence: sequence, Kind: kind})
	if err != nil {
		panic(err)
	}
	return wire
}
