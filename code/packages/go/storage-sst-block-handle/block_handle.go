// Package storagesstblockhandle encodes and decodes canonical LevelDB block
// handles without accessing the referenced file or block.
package storagesstblockhandle

import (
	"encoding/binary"
	"errors"
	"fmt"
)

const Unset uint64 = ^uint64(0)

var (
	ErrTruncated    = errors.New("SST block handle: truncated varint")
	ErrOverflow     = errors.New("SST block handle: unsigned varint overflows 64 bits")
	ErrNoncanonical = errors.New("SST block handle: varint is not minimally encoded")
	ErrUnsetField   = errors.New("SST block handle: all-ones field is reserved as unset")
)

// Handle describes a block's starting file offset and stored payload size.
// Size excludes any block trailer. Neither field may equal Unset.
type Handle struct {
	Offset uint64
	Size   uint64
}

// Encode emits the shortest unsigned-varint representation of Offset followed
// by Size. The returned slice is newly allocated and detached.
func Encode(handle Handle) ([]byte, error) {
	if handle.Offset == Unset {
		return nil, fmt.Errorf("%w: offset", ErrUnsetField)
	}
	if handle.Size == Unset {
		return nil, fmt.Errorf("%w: size", ErrUnsetField)
	}
	var scratch [20]byte
	length := binary.PutUvarint(scratch[:], handle.Offset)
	length += binary.PutUvarint(scratch[length:], handle.Size)
	encoded := make([]byte, length)
	copy(encoded, scratch[:length])
	return encoded, nil
}

// Decode reads two canonical unsigned varints from the start of input. It
// returns the exact consumed length and leaves any trailing bytes untouched.
// Failure returns a zero Handle and zero bytes consumed.
func Decode(input []byte) (Handle, int, error) {
	offset, offsetBytes, err := readField(input)
	if err != nil {
		return Handle{}, 0, fmt.Errorf("%w: offset", err)
	}
	size, sizeBytes, err := readField(input[offsetBytes:])
	if err != nil {
		return Handle{}, 0, fmt.Errorf("%w: size", err)
	}
	return Handle{Offset: offset, Size: size}, offsetBytes + sizeBytes, nil
}

func readField(input []byte) (uint64, int, error) {
	value, consumed := binary.Uvarint(input)
	if consumed == 0 {
		if len(input) >= 10 {
			return 0, 0, ErrOverflow
		}
		return 0, 0, ErrTruncated
	}
	if consumed < 0 {
		return 0, 0, ErrOverflow
	}
	if consumed > 1 && input[consumed-1] == 0 {
		return 0, 0, ErrNoncanonical
	}
	if value == Unset {
		return 0, 0, ErrUnsetField
	}
	return value, consumed, nil
}
