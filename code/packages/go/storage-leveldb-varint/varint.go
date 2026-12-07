// Package storageleveldbvarint encodes and decodes the unsigned varints used
// by LevelDB's version 1.23 manifest records.
package storageleveldbvarint

import (
	"encoding/binary"
	"errors"
)

var (
	ErrTruncated = errors.New("LevelDB varint: input ends before a terminating byte")
	ErrTooLong   = errors.New("LevelDB varint: continuation exceeds the width limit")
)

// Append32 appends the canonical unsigned base-128 representation of value.
// It preserves dst's prefix and follows Go append's capacity and ownership
// behavior.
func Append32(dst []byte, value uint32) []byte {
	return binary.AppendUvarint(dst, uint64(value))
}

// Append64 appends the canonical unsigned base-128 representation of value.
// It preserves dst's prefix and follows Go append's capacity and ownership
// behavior.
func Append64(dst []byte, value uint64) []byte {
	return binary.AppendUvarint(dst, value)
}

// Decode32 decodes one LevelDB-compatible unsigned varint. The decoder reads
// no more than five bytes, accepts non-minimal encodings, and truncates excess
// terminal payload bits to uint32 width. Trailing bytes remain for the caller.
// Both returned values are zero when decoding fails.
func Decode32(src []byte) (uint32, int, error) {
	value, consumed, err := decode(src, 5)
	if err != nil {
		return 0, 0, err
	}
	return uint32(value), consumed, nil
}

// Decode64 decodes one LevelDB-compatible unsigned varint. The decoder reads
// no more than ten bytes, accepts non-minimal encodings, and truncates excess
// terminal payload bits to uint64 width. Trailing bytes remain for the caller.
// Both returned values are zero when decoding fails.
func Decode64(src []byte) (uint64, int, error) {
	return decode(src, 10)
}

func decode(src []byte, width int) (uint64, int, error) {
	var value uint64
	for i := 0; i < width; i++ {
		if i >= len(src) {
			return 0, 0, ErrTruncated
		}

		b := src[i]
		value |= uint64(b&0x7f) << (7 * i)
		if b < 0x80 {
			return value, i + 1, nil
		}
	}

	return 0, 0, ErrTooLong
}
