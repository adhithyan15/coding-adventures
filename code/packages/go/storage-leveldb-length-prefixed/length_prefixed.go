// Package storageleveldblengthprefixed reads and writes bounded fields in
// LevelDB 1.23 length-prefixed byte sequences.
package storageleveldblengthprefixed

import (
	"errors"

	"github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-varint"
)

var (
	ErrFieldTooLarge = errors.New("LevelDB length-prefixed field: declared length exceeds limit")
	ErrShortPayload  = errors.New("LevelDB length-prefixed field: payload is incomplete")
)

// Read decodes one uint32 varint length and returns a read-only borrow of the
// following field bytes. The returned slice has capacity equal to its length
// so appending cannot expose bytes after the field. The caller must keep input
// stable while using field and clone it before retaining it beyond that
// lifetime. Trailing input is not consumed. Every refusal returns nil, zero
// consumed bytes, and the original error.
func Read(input []byte, maxBytes uint32) (field []byte, consumed int, err error) {
	length, prefixBytes, err := storageleveldbvarint.Decode32(input)
	if err != nil {
		return nil, 0, err
	}
	if length > maxBytes {
		return nil, 0, ErrFieldTooLarge
	}

	available := len(input) - prefixBytes
	if uint64(length) > uint64(available) {
		return nil, 0, ErrShortPayload
	}

	fieldLength := int(length)
	consumed = prefixBytes + fieldLength
	return input[prefixBytes:consumed:consumed], consumed, nil
}

// Encode returns a detached canonical uint32-varint length followed by field.
// The caller's maximum is checked before allocating or copying. ErrFieldTooLarge
// also reports a prefix-plus-payload extent that cannot fit in an int.
func Encode(field []byte, maxBytes uint32) ([]byte, error) {
	if uint64(len(field)) > uint64(maxBytes) {
		return nil, ErrFieldTooLarge
	}

	var prefix [5]byte
	encodedPrefix := storageleveldbvarint.Append32(prefix[:0], uint32(len(field)))
	total, ok := checkedExtent(len(encodedPrefix), len(field))
	if !ok {
		return nil, ErrFieldTooLarge
	}

	encoded := make([]byte, total)
	copy(encoded, encodedPrefix)
	copy(encoded[len(encodedPrefix):], field)
	return encoded, nil
}

// checkedExtent reports whether a prefix and payload fit in one int-sized
// allocation. Keeping the arithmetic here makes the 32-bit boundary testable
// without constructing an enormous byte slice.
func checkedExtent(prefixBytes, payloadBytes int) (int, bool) {
	maxInt := int(^uint(0) >> 1)
	if prefixBytes < 0 || payloadBytes < 0 || payloadBytes > maxInt-prefixBytes {
		return 0, false
	}
	return prefixBytes + payloadBytes, true
}
