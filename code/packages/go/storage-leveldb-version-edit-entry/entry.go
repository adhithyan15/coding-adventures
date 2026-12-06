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
	ErrUnknownTag        = errors.New("LevelDB VersionEdit: unknown tag")
	ErrInvalidLevel      = errors.New("LevelDB VersionEdit: invalid level")
	ErrEmptyKey          = errors.New("LevelDB VersionEdit: internal key is empty")
	ErrEntrySizeOverflow = errors.New("LevelDB VersionEdit: encoded entry size exceeds int")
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

// EncodedSize validates entry and returns its canonical wire size without
// allocating. It shares the same preflight as Encode.
func EncodedSize(entry Entry, maxFieldBytes uint32) (int, error) {
	return preflight(entry, maxFieldBytes)
}

// Encode serializes one entry with canonical varints. The returned bytes are
// owned by the caller. It uses the same validation and signed-size preflight
// as EncodedSize and returns nil on refusal.
func Encode(entry Entry, maxFieldBytes uint32) ([]byte, error) {
	size, err := preflight(entry, maxFieldBytes)
	if err != nil {
		return nil, err
	}

	encoded := make([]byte, 0, size)
	encoded = storageleveldbvarint.Append32(encoded, entry.Tag)
	switch entry.Tag {
	case TagComparator:
		encoded = appendField(encoded, entry.Comparator)
	case TagLogNumber, TagNextFileNumber, TagLastSequence, TagPrevLogNumber:
		encoded = storageleveldbvarint.Append64(encoded, entry.Number)
	case TagCompactPointer:
		encoded = storageleveldbvarint.Append32(encoded, entry.Level)
		encoded = appendField(encoded, entry.Key)
	case TagDeletedFile:
		encoded = storageleveldbvarint.Append32(encoded, entry.Level)
		encoded = storageleveldbvarint.Append64(encoded, entry.Number)
	case TagNewFile:
		encoded = storageleveldbvarint.Append32(encoded, entry.Level)
		encoded = storageleveldbvarint.Append64(encoded, entry.Number)
		encoded = storageleveldbvarint.Append64(encoded, entry.FileSize)
		encoded = appendField(encoded, entry.Smallest)
		encoded = appendField(encoded, entry.Largest)
	}
	return encoded, nil
}

func preflight(entry Entry, maxFieldBytes uint32) (int, error) {
	// At most two fields are admitted, and each is bounded by uint32 length.
	// The complete wire size therefore fits in uint64 even before the final
	// architecture-specific int check.
	size := uint64(varintSize(uint64(entry.Tag)))
	var err error
	switch entry.Tag {
	case TagComparator:
		size, err = addFieldSize(size, entry.Comparator, maxFieldBytes)
	case TagLogNumber, TagNextFileNumber, TagLastSequence, TagPrevLogNumber:
		size += uint64(varintSize(entry.Number))
	case TagCompactPointer:
		if entry.Level > MaxLevel {
			return 0, ErrInvalidLevel
		}
		size += uint64(varintSize(uint64(entry.Level)))
		size, err = addKeySize(size, entry.Key, maxFieldBytes)
		if err != nil {
			return 0, err
		}
	case TagDeletedFile:
		if entry.Level > MaxLevel {
			return 0, ErrInvalidLevel
		}
		size += uint64(varintSize(uint64(entry.Level))) + uint64(varintSize(entry.Number))
	case TagNewFile:
		if entry.Level > MaxLevel {
			return 0, ErrInvalidLevel
		}
		size += uint64(varintSize(uint64(entry.Level))) + uint64(varintSize(entry.Number)) + uint64(varintSize(entry.FileSize))
		size, err = addKeySize(size, entry.Smallest, maxFieldBytes)
		if err != nil {
			return 0, err
		}
		size, err = addKeySize(size, entry.Largest, maxFieldBytes)
		if err != nil {
			return 0, err
		}
	default:
		return 0, ErrUnknownTag
	}
	if err != nil {
		return 0, err
	}
	return checkedNativeSize(size)
}

func checkedNativeSize(size uint64) (int, error) {
	if size > uint64(^uint(0)>>1) {
		return 0, ErrEntrySizeOverflow
	}
	return int(size), nil
}

func addKeySize(current uint64, field []byte, maxFieldBytes uint32) (uint64, error) {
	if len(field) == 0 {
		return 0, ErrEmptyKey
	}
	return addFieldSize(current, field, maxFieldBytes)
}

func addFieldSize(current uint64, field []byte, maxFieldBytes uint32) (uint64, error) {
	fieldLength := uint64(len(field))
	if fieldLength > uint64(maxFieldBytes) {
		return 0, storageleveldblengthprefixed.ErrFieldTooLarge
	}
	return current + uint64(varintSize(fieldLength)) + fieldLength, nil
}

func varintSize(value uint64) int {
	size := 1
	for value >= 0x80 {
		size++
		value >>= 7
	}
	return size
}

func appendField(destination, field []byte) []byte {
	destination = storageleveldbvarint.Append32(destination, uint32(len(field)))
	return append(destination, field...)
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
