// Package storageleveldbinternalkey parses, encodes, and orders LevelDB 1.23
// bytewise internal keys.
package storageleveldbinternalkey

import (
	"bytes"
	"encoding/binary"
	"errors"
)

const (
	// Deletion marks an internal key that removes a user key.
	Deletion Kind = 0
	// Value marks an internal key that supplies a user value.
	Value Kind = 1
	// MaxSequence is the largest sequence representable in an internal key.
	MaxSequence  uint64 = (1 << 56) - 1
	trailerBytes        = 8
)

var (
	ErrTruncated   = errors.New("LevelDB internal key: truncated trailer")
	ErrKind        = errors.New("LevelDB internal key: invalid kind")
	ErrSequence    = errors.New("LevelDB internal key: sequence out of range")
	ErrKeyTooLarge = errors.New("LevelDB internal key: user key too large")
)

// Kind identifies whether an internal key stores or deletes a value.
type Kind uint8

// Key is the parsed user key, sequence, and record kind. Parse borrows UserKey
// from the input and limits its capacity to the user-key bytes.
type Key struct {
	UserKey  []byte
	Sequence uint64
	Kind     Kind
}

// Parse decodes the eight-byte little-endian sequence/kind trailer. The user
// key remains borrowed from wire, so the caller must keep wire stable.
func Parse(wire []byte) (Key, error) {
	if len(wire) < trailerBytes {
		return Key{}, ErrTruncated
	}
	userEnd := len(wire) - trailerBytes
	packed := binary.LittleEndian.Uint64(wire[userEnd:])
	kind := Kind(packed & 0xff)
	if kind != Deletion && kind != Value {
		return Key{}, ErrKind
	}
	return Key{UserKey: wire[:userEnd:userEnd], Sequence: packed >> 8, Kind: kind}, nil
}

// Encode returns a detached internal-key wire representation. Sequence is
// checked before kind and portable final-length validation.
func Encode(key Key) ([]byte, error) {
	if key.Sequence > MaxSequence {
		return nil, ErrSequence
	}
	if key.Kind != Deletion && key.Kind != Value {
		return nil, ErrKind
	}
	maxInt := int(^uint(0) >> 1)
	if len(key.UserKey) > maxInt-trailerBytes {
		return nil, ErrKeyTooLarge
	}
	wire := make([]byte, len(key.UserKey)+trailerBytes)
	copy(wire, key.UserKey)
	packed := key.Sequence<<8 | uint64(key.Kind)
	binary.LittleEndian.PutUint64(wire[len(key.UserKey):], packed)
	return wire, nil
}

// Compare returns -1, 0, or 1 using LevelDB's internal-key order: bytewise
// ascending user key, then descending sequence and descending kind. A value
// therefore sorts before a deletion at the same sequence.
func Compare(left, right []byte) (int, error) {
	leftKey, err := Parse(left)
	if err != nil {
		return 0, err
	}
	rightKey, err := Parse(right)
	if err != nil {
		return 0, err
	}
	if order := bytes.Compare(leftKey.UserKey, rightKey.UserKey); order != 0 {
		return order, nil
	}
	if leftKey.Sequence > rightKey.Sequence {
		return -1, nil
	}
	if leftKey.Sequence < rightKey.Sequence {
		return 1, nil
	}
	if leftKey.Kind > rightKey.Kind {
		return -1, nil
	}
	if leftKey.Kind < rightKey.Kind {
		return 1, nil
	}
	return 0, nil
}
