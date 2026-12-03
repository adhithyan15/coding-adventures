// Package storageleveldbversioneditentry reads one bounded VersionEdit wire
// entry from a LevelDB 1.23 manifest.
package storageleveldbversioneditentry

import (
	"errors"

	storageleveldblengthprefixed "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-length-prefixed"
	storageleveldbvarint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint"
)

const (
	TagComparator     uint32 = 1
	TagLogNumber      uint32 = 2
	TagNextFileNumber uint32 = 3
	TagLastSequence   uint32 = 4
	TagCompactPointer uint32 = 5
	TagDeletedFile    uint32 = 6
	TagNewFile        uint32 = 7
	TagPrevLogNumber  uint32 = 9
	MaxLevel                 = 6
)

var (
	ErrUnknownTag   = errors.New("LevelDB VersionEdit: unknown tag")
	ErrInvalidLevel = errors.New("LevelDB VersionEdit: invalid level")
	ErrEmptyKey     = errors.New("LevelDB VersionEdit: internal key is empty")
)

// Entry contains the fields carried by one VersionEdit tag. Fields not used
// by the tag remain zero-valued. Byte slices borrow input and have exact
// capacity. Keep input stable while using them and copy any bytes that must
// outlive the input.
type Entry struct {
	Tag        uint32
	Level      uint32
	Number     uint64
	FileSize   uint64
	Comparator []byte
	Key        []byte
	Smallest   []byte
	Largest    []byte
}

// Read decodes one wire entry and returns its byte count. It leaves following
// entries to the caller and returns a zero Entry and zero count on every
// refusal. maxFieldBytes independently bounds each byte-string field.
func Read(input []byte, maxFieldBytes uint32) (Entry, int, error) {
	tag, position, err := storageleveldbvarint.Decode32(input)
	if err != nil {
		return Entry{}, 0, err
	}

	entry := Entry{Tag: tag}
	switch tag {
	case TagComparator:
		entry.Comparator, position, err = readField(input, position, maxFieldBytes)
	case TagLogNumber, TagNextFileNumber, TagLastSequence, TagPrevLogNumber:
		entry.Number, position, err = readNumber(input, position)
	case TagCompactPointer:
		entry.Level, position, err = readLevel(input, position)
		if err == nil {
			entry.Key, position, err = readKey(input, position, maxFieldBytes)
		}
	case TagDeletedFile:
		entry.Level, position, err = readLevel(input, position)
		if err == nil {
			entry.Number, position, err = readNumber(input, position)
		}
	case TagNewFile:
		entry.Level, position, err = readLevel(input, position)
		if err == nil {
			entry.Number, position, err = readNumber(input, position)
		}
		if err == nil {
			entry.FileSize, position, err = readNumber(input, position)
		}
		if err == nil {
			entry.Smallest, position, err = readKey(input, position, maxFieldBytes)
		}
		if err == nil {
			entry.Largest, position, err = readKey(input, position, maxFieldBytes)
		}
	default:
		return Entry{}, 0, ErrUnknownTag
	}
	if err != nil {
		return Entry{}, 0, err
	}
	return entry, position, nil
}

func readLevel(input []byte, position int) (uint32, int, error) {
	level, n, err := storageleveldbvarint.Decode32(input[position:])
	if err != nil {
		return 0, 0, err
	}
	if level > MaxLevel {
		return 0, 0, ErrInvalidLevel
	}
	return level, position + n, nil
}

func readNumber(input []byte, position int) (uint64, int, error) {
	number, n, err := storageleveldbvarint.Decode64(input[position:])
	if err != nil {
		return 0, 0, err
	}
	return number, position + n, nil
}

func readKey(input []byte, position int, maxFieldBytes uint32) ([]byte, int, error) {
	field, next, err := readField(input, position, maxFieldBytes)
	if err != nil {
		return nil, 0, err
	}
	if len(field) == 0 {
		return nil, 0, ErrEmptyKey
	}
	return field, next, nil
}

func readField(input []byte, position int, maxFieldBytes uint32) ([]byte, int, error) {
	field, n, err := storageleveldblengthprefixed.Read(input[position:], maxFieldBytes)
	if err != nil {
		return nil, 0, err
	}
	return field, position + n, nil
}
