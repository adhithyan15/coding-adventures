// Package storageleveldbcurrentpointer encodes and decodes LevelDB CURRENT
// pointer contents without performing file operations.
package storageleveldbcurrentpointer

import (
	"errors"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
)

const MaxPointerBytes = 64

var (
	ErrTooLarge                = errors.New("LevelDB CURRENT pointer: too large")
	ErrMalformed               = errors.New("LevelDB CURRENT pointer: malformed")
	ErrInvalidDescriptorNumber = errors.New("LevelDB CURRENT pointer: invalid descriptor number")
)

// Pointer identifies the exact descriptor basename selected by CURRENT.
// Name preserves accepted leading zeroes and owns its string storage.
type Pointer struct {
	Name   string
	Number uint64
}

// Encode returns the canonical descriptor basename and one newline.
func Encode(number uint64) ([]byte, error) {
	if number == 0 {
		return nil, ErrInvalidDescriptorNumber
	}
	name, err := storageleveldbfilename.Format(storageleveldbfilename.File{
		Kind:   storageleveldbfilename.Descriptor,
		Number: number,
	})
	if err != nil {
		return nil, err
	}
	encoded := make([]byte, len(name)+1)
	copy(encoded, name)
	encoded[len(name)] = '\n'
	return encoded, nil
}

// Decode validates one bounded CURRENT pointer and preserves its descriptor
// spelling exactly. The input is not retained.
func Decode(input []byte) (Pointer, error) {
	if len(input) > MaxPointerBytes {
		return Pointer{}, ErrTooLarge
	}
	if len(input) == 0 || input[len(input)-1] != '\n' {
		return Pointer{}, ErrMalformed
	}
	name := string(input[:len(input)-1])
	file, err := storageleveldbfilename.Parse(name)
	if err != nil || file.Kind != storageleveldbfilename.Descriptor {
		return Pointer{}, ErrMalformed
	}
	if file.Number == 0 {
		return Pointer{}, ErrInvalidDescriptorNumber
	}
	return Pointer{Name: name, Number: file.Number}, nil
}
