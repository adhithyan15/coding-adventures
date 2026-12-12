// Package storagelsminternalkey encodes and orders versioned memtable keys.
// The user bytes remain opaque; the fixed-width suffix carries sequence and kind.
package storagelsminternalkey

import (
	"bytes"
	"encoding/binary"
	"errors"
)

const (
	// TagBytes is the fixed width of the sequence-and-kind suffix.
	TagBytes = 8
	// MaxEncodedKeyBytes is the reference profile's encoded-key limit.
	MaxEncodedKeyBytes = 65_536
	// MaxSequence is the largest sequence representable by the 56-bit tag field.
	MaxSequence uint64 = 1<<56 - 1
)

var (
	ErrEncodedKeyTooLarge = errors.New("storage LSM internal key: encoded key exceeds 65,536 bytes")
	ErrInvalidKeyWidth    = errors.New("storage LSM internal key: encoded key is shorter than its eight-byte tag")
	ErrSequenceOverflow   = errors.New("storage LSM internal key: sequence exceeds 56 bits")
	ErrUnknownKind        = errors.New("storage LSM internal key: unknown record kind")
)

// Kind is the record operation packed into the low eight bits of the tag.
type Kind uint8

const (
	KindDeletion Kind = 0
	KindValue    Kind = 1
)

// Key is a decoded internal key. Decode owns UserKey.
type Key struct {
	UserKey  []byte
	Sequence uint64
	Kind     Kind
}

// Encode appends the little-endian numeric tag to userKey and returns owned
// storage. The numeric tag is sequence<<8 | kind.
func Encode(userKey []byte, sequence uint64, kind Kind) ([]byte, error) {
	if len(userKey) > MaxEncodedKeyBytes-TagBytes {
		return nil, ErrEncodedKeyTooLarge
	}
	if !validKind(kind) {
		return nil, ErrUnknownKind
	}
	if sequence > MaxSequence {
		return nil, ErrSequenceOverflow
	}
	encoded := make([]byte, len(userKey)+TagBytes)
	copy(encoded, userKey)
	binary.LittleEndian.PutUint64(encoded[len(userKey):], sequence<<8|uint64(kind))
	return encoded, nil
}

// Decode validates an encoded key and returns its user bytes in detached
// storage together with the sequence and kind from its numeric tag.
func Decode(encoded []byte) (Key, error) {
	userLength, tag, kind, err := inspectTag(encoded)
	if err != nil {
		return Key{}, err
	}
	return Key{
		UserKey:  bytes.Clone(encoded[:userLength]),
		Sequence: tag >> 8,
		Kind:     kind,
	}, nil
}

// Compare orders valid encodings by ascending unsigned user bytes, then by
// descending numeric tag. It returns -1, 0, or 1 and borrows its inputs only
// until the call returns.
func Compare(left, right []byte) (int, error) {
	leftLength, leftTag, _, err := inspectTag(left)
	if err != nil {
		return 0, err
	}
	rightLength, rightTag, _, err := inspectTag(right)
	if err != nil {
		return 0, err
	}
	if order := bytes.Compare(left[:leftLength], right[:rightLength]); order != 0 {
		return order, nil
	}
	if leftTag > rightTag {
		return -1, nil
	}
	if leftTag < rightTag {
		return 1, nil
	}
	return 0, nil
}

func inspectTag(encoded []byte) (int, uint64, Kind, error) {
	if len(encoded) > MaxEncodedKeyBytes {
		return 0, 0, 0, ErrEncodedKeyTooLarge
	}
	if len(encoded) < TagBytes {
		return 0, 0, 0, ErrInvalidKeyWidth
	}
	tag := binary.LittleEndian.Uint64(encoded[len(encoded)-TagBytes:])
	kind := Kind(tag & 0xff)
	if !validKind(kind) {
		return 0, 0, 0, ErrUnknownKind
	}
	return len(encoded) - TagBytes, tag, kind, nil
}

func validKind(kind Kind) bool {
	return kind == KindDeletion || kind == KindValue
}
