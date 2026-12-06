// Package storageleveldbversionedit decodes one complete LevelDB 1.23
// VersionEdit record into detached fields.
package storageleveldbversionedit

import (
	"bytes"
	"errors"
	"slices"

	storageleveldbversioneditentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry"
)

var (
	ErrInvalidEntryLimit = errors.New("LevelDB VersionEdit: negative entry limit")
	ErrTooManyEntries    = errors.New("LevelDB VersionEdit: entry limit exceeded")
)

// OptionalBytes retains whether a byte-valued singleton appeared, including
// when its valid wire value is empty.
type OptionalBytes struct {
	Present bool
	Value   []byte
}

// OptionalNumber retains whether a scalar singleton appeared, including a
// valid encoded zero.
type OptionalNumber struct {
	Present bool
	Value   uint64
}

// CompactPointer is one ordered level and internal-key wire entry.
type CompactPointer struct {
	Level uint32
	Key   []byte
}

// DeletedFile is one unique (level, file number) deletion pair.
type DeletedFile struct {
	Level  uint32
	Number uint64
}

// NewFile is one ordered file declaration with opaque internal-key bytes.
type NewFile struct {
	Level    uint32
	Number   uint64
	FileSize uint64
	Smallest []byte
	Largest  []byte
}

// Edit is the detached result of decoding one complete record. Repeated
// compact pointers and new files keep wire order. DeletedFiles are sorted by
// ascending level and then file number.
type Edit struct {
	Comparator      OptionalBytes
	LogNumber       OptionalNumber
	PrevLogNumber   OptionalNumber
	NextFileNumber  OptionalNumber
	LastSequence    OptionalNumber
	CompactPointers []CompactPointer
	DeletedFiles    []DeletedFile
	NewFiles        []NewFile
}

// Decode reads the entire record, bounded by maxEntries and maxFieldBytes.
// It returns a zero Edit on every refusal. An empty record is valid even when
// maxEntries is zero. Byte-valued results are detached from input.
func Decode(input []byte, maxEntries int, maxFieldBytes uint32) (Edit, error) {
	if maxEntries < 0 {
		return Edit{}, ErrInvalidEntryLimit
	}

	var edit Edit
	var deleted map[DeletedFile]struct{}
	position := 0
	entries := 0
	for position < len(input) {
		if entries >= maxEntries {
			return Edit{}, ErrTooManyEntries
		}
		entry, consumed, err := storageleveldbversioneditentry.Read(input[position:], maxFieldBytes)
		if err != nil {
			return Edit{}, err
		}
		position += consumed
		entries++
		if entry.Tag == storageleveldbversioneditentry.TagDeletedFile && deleted == nil {
			deleted = make(map[DeletedFile]struct{})
		}
		edit.apply(entry, deleted)
	}
	edit.finish(deleted)
	return edit, nil
}

func (edit *Edit) apply(entry storageleveldbversioneditentry.Entry, deleted map[DeletedFile]struct{}) {
	switch entry.Tag {
	case storageleveldbversioneditentry.TagComparator:
		edit.Comparator = OptionalBytes{Present: true, Value: entry.Comparator}
	case storageleveldbversioneditentry.TagLogNumber:
		edit.LogNumber = OptionalNumber{Present: true, Value: entry.Number}
	case storageleveldbversioneditentry.TagPrevLogNumber:
		edit.PrevLogNumber = OptionalNumber{Present: true, Value: entry.Number}
	case storageleveldbversioneditentry.TagNextFileNumber:
		edit.NextFileNumber = OptionalNumber{Present: true, Value: entry.Number}
	case storageleveldbversioneditentry.TagLastSequence:
		edit.LastSequence = OptionalNumber{Present: true, Value: entry.Number}
	case storageleveldbversioneditentry.TagCompactPointer:
		edit.CompactPointers = append(edit.CompactPointers, CompactPointer{Level: entry.Level, Key: entry.Key})
	case storageleveldbversioneditentry.TagDeletedFile:
		deleted[DeletedFile{Level: entry.Level, Number: entry.Number}] = struct{}{}
	case storageleveldbversioneditentry.TagNewFile:
		edit.NewFiles = append(edit.NewFiles, NewFile{
			Level: entry.Level, Number: entry.Number, FileSize: entry.FileSize,
			Smallest: entry.Smallest, Largest: entry.Largest,
		})
	}
}

func (edit *Edit) finish(deleted map[DeletedFile]struct{}) {
	if edit.Comparator.Present {
		edit.Comparator.Value = bytes.Clone(edit.Comparator.Value)
	}
	for index := range edit.CompactPointers {
		edit.CompactPointers[index].Key = bytes.Clone(edit.CompactPointers[index].Key)
	}
	for index := range edit.NewFiles {
		edit.NewFiles[index].Smallest = bytes.Clone(edit.NewFiles[index].Smallest)
		edit.NewFiles[index].Largest = bytes.Clone(edit.NewFiles[index].Largest)
	}

	if len(deleted) == 0 {
		return
	}
	edit.DeletedFiles = make([]DeletedFile, 0, len(deleted))
	for file := range deleted {
		edit.DeletedFiles = append(edit.DeletedFiles, file)
	}
	sortDeleted(edit.DeletedFiles)
}

func sortDeleted(files []DeletedFile) {
	slices.SortFunc(files, compareDeleted)
}

func compareDeleted(left, right DeletedFile) int {
	if left.Level < right.Level {
		return -1
	}
	if left.Level > right.Level {
		return 1
	}
	if left.Number < right.Number {
		return -1
	}
	if left.Number > right.Number {
		return 1
	}
	return 0
}
