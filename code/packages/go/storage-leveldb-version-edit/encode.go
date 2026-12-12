package storageleveldbversionedit

import (
	"errors"
	"slices"

	storageleveldbversioneditentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry"
)

var (
	ErrInvalidRecordLimit = errors.New("LevelDB VersionEdit: negative record byte limit")
	ErrRecordTooLarge     = errors.New("LevelDB VersionEdit: encoded record exceeds byte limit")
)

// Encode serializes one canonical LevelDB 1.23 VersionEdit record. It first
// validates and sizes every emitted entry against maxRecordBytes, then emits
// the detached bytes. On refusal it returns nil and the original error.
func Encode(edit Edit, maxRecordBytes int, maxFieldBytes uint32) ([]byte, error) {
	if maxRecordBytes < 0 {
		return nil, ErrInvalidRecordLimit
	}

	deleted := canonicalDeleted(edit.DeletedFiles)
	total := 0
	if err := walkEntries(edit, deleted, func(entry storageleveldbversioneditentry.Entry) error {
		size, err := storageleveldbversioneditentry.EncodedSize(entry, maxFieldBytes)
		if err != nil {
			return err
		}
		if size > maxRecordBytes-total {
			return ErrRecordTooLarge
		}
		total += size
		return nil
	}); err != nil {
		return nil, err
	}

	encoded := make([]byte, 0, total)
	if err := walkEntries(edit, deleted, func(entry storageleveldbversioneditentry.Entry) error {
		wireEntry, err := storageleveldbversioneditentry.Encode(entry, maxFieldBytes)
		if err != nil {
			return err
		}
		encoded = append(encoded, wireEntry...)
		return nil
	}); err != nil {
		return nil, err
	}
	return encoded, nil
}

func walkEntries(edit Edit, deleted []DeletedFile, visit func(storageleveldbversioneditentry.Entry) error) error {
	if edit.Comparator.Present {
		if err := visit(storageleveldbversioneditentry.Entry{Tag: storageleveldbversioneditentry.TagComparator, Comparator: edit.Comparator.Value}); err != nil {
			return err
		}
	}
	if edit.LogNumber.Present {
		if err := visit(storageleveldbversioneditentry.Entry{Tag: storageleveldbversioneditentry.TagLogNumber, Number: edit.LogNumber.Value}); err != nil {
			return err
		}
	}
	if edit.PrevLogNumber.Present {
		if err := visit(storageleveldbversioneditentry.Entry{Tag: storageleveldbversioneditentry.TagPrevLogNumber, Number: edit.PrevLogNumber.Value}); err != nil {
			return err
		}
	}
	if edit.NextFileNumber.Present {
		if err := visit(storageleveldbversioneditentry.Entry{Tag: storageleveldbversioneditentry.TagNextFileNumber, Number: edit.NextFileNumber.Value}); err != nil {
			return err
		}
	}
	if edit.LastSequence.Present {
		if err := visit(storageleveldbversioneditentry.Entry{Tag: storageleveldbversioneditentry.TagLastSequence, Number: edit.LastSequence.Value}); err != nil {
			return err
		}
	}
	for _, pointer := range edit.CompactPointers {
		if err := visit(storageleveldbversioneditentry.Entry{Tag: storageleveldbversioneditentry.TagCompactPointer, Level: pointer.Level, Key: pointer.Key}); err != nil {
			return err
		}
	}
	for _, file := range deleted {
		if err := visit(storageleveldbversioneditentry.Entry{Tag: storageleveldbversioneditentry.TagDeletedFile, Level: file.Level, Number: file.Number}); err != nil {
			return err
		}
	}
	for _, file := range edit.NewFiles {
		if err := visit(storageleveldbversioneditentry.Entry{
			Tag: storageleveldbversioneditentry.TagNewFile, Level: file.Level,
			Number: file.Number, FileSize: file.FileSize, Smallest: file.Smallest, Largest: file.Largest,
		}); err != nil {
			return err
		}
	}
	return nil
}

func canonicalDeleted(files []DeletedFile) []DeletedFile {
	if len(files) == 0 {
		return nil
	}
	ordered := slices.Clone(files)
	sortDeleted(ordered)
	return slices.Compact(ordered)
}
