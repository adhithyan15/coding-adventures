// Package storageleveldblengthprefixed reads one bounded borrowed field from
// a LevelDB 1.23 length-prefixed byte sequence.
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
