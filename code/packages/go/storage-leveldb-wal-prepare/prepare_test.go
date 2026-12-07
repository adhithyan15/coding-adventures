package storageleveldbwalprepare

import (
	"errors"
	"io/fs"
	"reflect"
	"testing"

	storageleveldbfilenumberreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-number-reservation"
	storageleveldbwalrotationplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-rotation-plan"
)

type fakeFile struct {
	events   *[]string
	syncErr  error
	closeErr error
	closes   int
}

func (file *fakeFile) Sync() error {
	*file.events = append(*file.events, "file.sync")
	return file.syncErr
}

func (file *fakeFile) Close() error {
	file.closes++
	*file.events = append(*file.events, "file.close")
	return file.closeErr
}

type fakeDirectory struct {
	events       []string
	file         File
	createErr    error
	directoryErr error
	createName   string
	createCalls  int
	dirSyncs     int
}

func (directory *fakeDirectory) CreateExclusive(name string) (File, error) {
	directory.createCalls++
	directory.createName = name
	directory.events = append(directory.events, "create:"+name)
	return directory.file, directory.createErr
}

func (directory *fakeDirectory) Sync() error {
	directory.dirSyncs++
	directory.events = append(directory.events, "directory.sync")
	return directory.directoryErr
}

func testStateAndCursor(t *testing.T) (storageleveldbwalrotationplan.State, storageleveldbfilenumberreservation.Cursor) {
	t.Helper()
	cursor, err := storageleveldbfilenumberreservation.NewLive(4, []uint64{3})
	if err != nil {
		t.Fatal(err)
	}
	return storageleveldbwalrotationplan.State{ActiveWAL: 3, LastSequence: 7}, cursor
}

func TestPrepareCreatesThenSyncsAndTransfersHeldFile(t *testing.T) {
	state, cursor := testStateAndCursor(t)
	directory := &fakeDirectory{}
	file := &fakeFile{events: &directory.events}
	directory.file = file

	prepared, err := Prepare(state, cursor, directory)
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(directory.events, []string{"create:000004.log", "file.sync", "directory.sync"}) {
		t.Fatalf("effects = %v", directory.events)
	}
	if directory.createName != "000004.log" || prepared.File != file || !prepared.Receipt.Ready ||
		prepared.Receipt.LastAcknowledged != StageDirectorySynced || !prepared.Receipt.CreateAttempted || !prepared.Receipt.EntryMayExist {
		t.Fatalf("prepared = %#v", prepared)
	}
	if prepared.Receipt.NextCursor.Next() != 5 || prepared.Receipt.Candidate.ActiveWAL != 4 || prepared.Receipt.Candidate.Pending.SequenceCutoff != 7 {
		t.Fatalf("receipt = %#v", prepared.Receipt)
	}
	if file.closes != 0 {
		t.Fatalf("successful held file was closed %d times", file.closes)
	}
	if err := prepared.File.Close(); err != nil {
		t.Fatal(err)
	}
	if file.closes != 1 {
		t.Fatalf("caller close count = %d", file.closes)
	}
}

func TestCreateFailureClosesReturnedHandleAndConsumesCandidate(t *testing.T) {
	state, cursor := testStateAndCursor(t)
	firstErr := fs.ErrExist
	directory := &fakeDirectory{createErr: firstErr}
	file := &fakeFile{events: &directory.events, closeErr: errors.New("close refused")}
	directory.file = file

	prepared, err := Prepare(state, cursor, directory)
	if err != firstErr {
		t.Fatalf("error = %v, want exact %v", err, firstErr)
	}
	if prepared.File != nil || prepared.Receipt.LastAcknowledged != StageReserved ||
		!prepared.Receipt.CreateAttempted || !prepared.Receipt.EntryMayExist || prepared.Receipt.CleanupCloseError != file.closeErr {
		t.Fatalf("failure receipt = %#v", prepared.Receipt)
	}
	if file.closes != 1 || directory.dirSyncs != 0 || len(directory.events) != 2 || directory.events[1] != "file.close" {
		t.Fatalf("cleanup effects = %v; closes=%d", directory.events, file.closes)
	}
	if prepared.Receipt.NextCursor.Next() != 5 {
		t.Fatalf("failed create reused number: next=%d", prepared.Receipt.NextCursor.Next())
	}
}

func TestFileSyncFailureClosesAndSkipsDirectorySync(t *testing.T) {
	state, cursor := testStateAndCursor(t)
	directory := &fakeDirectory{}
	fileErr := errors.New("file sync refused")
	closeErr := errors.New("close refused")
	file := &fakeFile{events: &directory.events, syncErr: fileErr, closeErr: closeErr}
	directory.file = file

	prepared, err := Prepare(state, cursor, directory)
	if err != fileErr {
		t.Fatalf("error = %v, want exact file sync error", err)
	}
	if prepared.File != nil || prepared.Receipt.LastAcknowledged != StageCreated || prepared.Receipt.CleanupCloseError != closeErr {
		t.Fatalf("receipt = %#v", prepared.Receipt)
	}
	if directory.dirSyncs != 0 || file.closes != 1 || !reflect.DeepEqual(directory.events, []string{"create:000004.log", "file.sync", "file.close"}) {
		t.Fatalf("effects = %v", directory.events)
	}
}

func TestDirectorySyncFailurePreservesFirstErrorAndCloses(t *testing.T) {
	state, cursor := testStateAndCursor(t)
	directoryErr := errors.New("directory sync refused")
	closeErr := errors.New("close refused")
	directory := &fakeDirectory{directoryErr: directoryErr}
	file := &fakeFile{events: &directory.events, closeErr: closeErr}
	directory.file = file

	prepared, err := Prepare(state, cursor, directory)
	if err != directoryErr {
		t.Fatalf("error = %v, want exact directory sync error", err)
	}
	if prepared.File != nil || prepared.Receipt.LastAcknowledged != StageFileSynced || prepared.Receipt.CleanupCloseError != closeErr || prepared.Receipt.Ready {
		t.Fatalf("receipt = %#v", prepared.Receipt)
	}
	if file.closes != 1 || directory.dirSyncs != 1 {
		t.Fatalf("close=%d directory sync=%d", file.closes, directory.dirSyncs)
	}
}

func TestNilCreateResultMayStillHaveCreatedEntry(t *testing.T) {
	state, cursor := testStateAndCursor(t)
	directory := &fakeDirectory{}
	prepared, err := Prepare(state, cursor, directory)
	if !errors.Is(err, ErrNilFile) {
		t.Fatalf("error = %v", err)
	}
	if prepared.File != nil || !prepared.Receipt.CreateAttempted || !prepared.Receipt.EntryMayExist || prepared.Receipt.NextCursor.Next() != 5 {
		t.Fatalf("receipt = %#v", prepared.Receipt)
	}
}

func TestExistingNameFailureStaysExcluded(t *testing.T) {
	state, cursor := testStateAndCursor(t)
	directory := &fakeDirectory{createErr: fs.ErrExist}
	prepared, err := Prepare(state, cursor, directory)
	if err != fs.ErrExist {
		t.Fatalf("error = %v, want exact fs.ErrExist", err)
	}
	if !prepared.Receipt.EntryMayExist || prepared.Receipt.WALName != "000004.log" || prepared.Receipt.NextCursor.Next() != 5 {
		t.Fatalf("existing WAL not excluded: %#v", prepared.Receipt)
	}
}

func TestPreflightRefusalHasNoDirectoryEffects(t *testing.T) {
	cursor, _ := storageleveldbfilenumberreservation.NewLive(4, []uint64{3})
	directory := &fakeDirectory{}
	prepared, err := Prepare(storageleveldbwalrotationplan.State{ActiveWAL: 3, HasPending: true}, cursor, directory)
	if !errors.Is(err, storageleveldbwalrotationplan.ErrImmutablePending) || prepared != (Prepared{}) {
		t.Fatalf("preflight = (%#v, %v)", prepared, err)
	}
	if directory.createCalls != 0 || directory.dirSyncs != 0 {
		t.Fatalf("preflight effects: %#v", directory)
	}
}

type nilDirectory struct{}

func (*nilDirectory) CreateExclusive(string) (File, error) { panic("typed nil directory called") }
func (*nilDirectory) Sync() error                          { panic("typed nil directory called") }

type nilFile struct{}

func (*nilFile) Sync() error  { panic("typed nil file synced") }
func (*nilFile) Close() error { panic("typed nil file closed") }

func TestNilDirectoryFormsHaveNoEffects(t *testing.T) {
	state, cursor := testStateAndCursor(t)
	var typedNil *nilDirectory
	for _, directory := range []Directory{nil, typedNil} {
		prepared, err := Prepare(state, cursor, directory)
		if !errors.Is(err, ErrNilDirectory) || prepared != (Prepared{}) {
			t.Fatalf("nil directory = (%#v, %v)", prepared, err)
		}
	}
}

func TestTypedNilFileDoesNotReceiveMethods(t *testing.T) {
	state, cursor := testStateAndCursor(t)
	directory := &fakeDirectory{}
	var typedNil *nilFile
	directory.file = typedNil
	prepared, err := Prepare(state, cursor, directory)
	if !errors.Is(err, ErrNilFile) || prepared.File != nil || !prepared.Receipt.EntryMayExist || prepared.Receipt.NextCursor.Next() != 5 {
		t.Fatalf("typed nil file = (%#v, %v)", prepared, err)
	}
}

func TestTypedNilFileWithCreateErrorPreservesRawError(t *testing.T) {
	state, cursor := testStateAndCursor(t)
	directory := &fakeDirectory{createErr: fs.ErrPermission}
	var typedNil *nilFile
	directory.file = typedNil
	prepared, err := Prepare(state, cursor, directory)
	if err != fs.ErrPermission || prepared.File != nil || prepared.Receipt.CleanupCloseError != nil {
		t.Fatalf("typed nil error path = (%#v, %v)", prepared, err)
	}
}

func FuzzPrepareKeepsSequenceAndCursorProgress(f *testing.F) {
	f.Add(uint64(3), uint64(4), uint64(7))
	f.Add(uint64(4), uint64(6), uint64(12))
	f.Fuzz(func(t *testing.T, active, next, cutoff uint64) {
		if active == 0 || next <= active || next == ^uint64(0) || cutoff > (1<<56)-1 {
			return
		}
		cursor, err := storageleveldbfilenumberreservation.NewLive(next, []uint64{active})
		if err != nil {
			return
		}
		directory := &fakeDirectory{}
		file := &fakeFile{events: &directory.events}
		directory.file = file
		prepared, err := Prepare(storageleveldbwalrotationplan.State{ActiveWAL: active, LastSequence: cutoff}, cursor, directory)
		if err != nil {
			if errors.Is(err, storageleveldbfilenumberreservation.ErrExhausted) || errors.Is(err, storageleveldbwalrotationplan.ErrCursorNotAdvanced) {
				return
			}
			t.Fatal(err)
		}
		if prepared.Receipt.Candidate.LastSequence != cutoff || prepared.Receipt.Candidate.Pending.SequenceCutoff != cutoff ||
			prepared.Receipt.NextCursor.Next() != prepared.Receipt.Candidate.ActiveWAL+1 || !prepared.Receipt.Ready {
			t.Fatalf("bad prepared result: %#v", prepared)
		}
	})
}

func FuzzPreparationFailureBoundaries(f *testing.F) {
	f.Add(uint8(0))
	f.Add(uint8(1))
	f.Add(uint8(2))
	f.Fuzz(func(t *testing.T, phase uint8) {
		state, cursor := testStateAndCursor(t)
		failure := errors.New("operation refused")
		closeErr := errors.New("close refused")
		directory := &fakeDirectory{}
		file := &fakeFile{events: &directory.events, closeErr: closeErr}
		directory.file = file
		wantStage := StageReserved
		wantEventCount := 2
		switch phase % 3 {
		case 0:
			directory.createErr = failure
		case 1:
			file.syncErr = failure
			wantStage = StageCreated
			wantEventCount = 3
		case 2:
			directory.directoryErr = failure
			wantStage = StageFileSynced
			wantEventCount = 4
		}
		prepared, err := Prepare(state, cursor, directory)
		if err != failure || prepared.File != nil || prepared.Receipt.LastAcknowledged != wantStage ||
			!prepared.Receipt.CreateAttempted || !prepared.Receipt.EntryMayExist || prepared.Receipt.NextCursor.Next() != 5 ||
			prepared.Receipt.CleanupCloseError != closeErr || file.closes != 1 || len(directory.events) != wantEventCount {
			t.Fatalf("phase %d: prepared=%#v err=%v events=%v closes=%d", phase%3, prepared, err, directory.events, file.closes)
		}
	})
}

func TestRetryUsesAdvancedCursorAndSkipsExistingName(t *testing.T) {
	state, cursor := testStateAndCursor(t)
	firstDir := &fakeDirectory{createErr: fs.ErrExist}
	first, err := Prepare(state, cursor, firstDir)
	if err != fs.ErrExist {
		t.Fatalf("first prepare error = %v", err)
	}
	secondDir := &fakeDirectory{}
	secondFile := &fakeFile{events: &secondDir.events}
	secondDir.file = secondFile
	second, err := Prepare(state, first.Receipt.NextCursor, secondDir)
	if err != nil {
		t.Fatal(err)
	}
	if first.Receipt.WALName != "000004.log" || first.Receipt.NextCursor.Next() != 5 ||
		second.Receipt.WALName != "000005.log" || second.Receipt.Candidate.ActiveWAL != 5 {
		t.Fatalf("first=%#v second=%#v", first.Receipt, second.Receipt)
	}
}
