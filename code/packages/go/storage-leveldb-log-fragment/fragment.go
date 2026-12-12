// Package storageleveldblogfragment encodes and decodes one bounded LevelDB
// physical log fragment.
package storageleveldblogfragment

import (
	"encoding/binary"
	"errors"

	"github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c"
)

const (
	BlockBytes      = 32_768
	HeaderBytes     = 7
	MaxPayloadBytes = BlockBytes - HeaderBytes
)

// Type is the raw physical type byte in the LevelDB 1.23 log format. FULL,
// FIRST, MIDDLE and LAST are the four fragment kinds recognized by Decode.
type Type byte

const (
	Full   Type = 1
	First  Type = 2
	Middle Type = 3
	Last   Type = 4
)

var (
	ErrInvalidBoundary  = errors.New("LevelDB log fragment: invalid block-relative boundary")
	ErrShortInput       = errors.New("LevelDB log fragment: input is shorter than declared fragment")
	ErrInvalidType      = errors.New("LevelDB log fragment: invalid fragment type")
	ErrChecksumMismatch = errors.New("LevelDB log fragment: masked CRC-32C does not match")
)

// Fragment owns its decoded payload bytes.
type Fragment struct {
	Type    Type
	Payload []byte
}

// Encode produces one complete physical record at offset in a 32,768-byte
// block. The checksum covers the type byte followed by payload.
func Encode(offset int64, typ Type, payload []byte) ([]byte, error) {
	if !validHeaderOffset(offset) {
		return nil, ErrInvalidBoundary
	}
	if !validType(typ) {
		return nil, ErrInvalidType
	}
	if int64(len(payload)) > int64(BlockBytes)-offset-HeaderBytes {
		return nil, ErrInvalidBoundary
	}

	frame := make([]byte, HeaderBytes+len(payload))
	binary.LittleEndian.PutUint16(frame[4:6], uint16(len(payload)))
	frame[6] = byte(typ)
	copy(frame[HeaderBytes:], payload)
	checksum := storagecrc32c.Mask(storagecrc32c.Checksum(frame[6:]))
	binary.LittleEndian.PutUint32(frame[:4], checksum)
	return frame, nil
}

// Decode reads exactly one recognized fragment from available, whose first
// byte is at the block-relative offset. Unknown types are rejected before
// checksum comparison. Following bytes are not consumed, and payload is owned.
func Decode(offset int64, available []byte) (Fragment, int, error) {
	return decode(offset, available, true)
}

// DecodeFrame verifies and reads one physical frame without classifying its
// raw type byte. Its payload is owned, and bytes after the frame are ignored.
func DecodeFrame(offset int64, available []byte) (Fragment, int, error) {
	return decode(offset, available, false)
}

func decode(offset int64, available []byte, requireKnownType bool) (Fragment, int, error) {
	if !validHeaderOffset(offset) {
		return Fragment{}, 0, ErrInvalidBoundary
	}
	if len(available) < HeaderBytes {
		return Fragment{}, 0, ErrShortInput
	}
	payloadLength := int(binary.LittleEndian.Uint16(available[4:6]))
	if int64(payloadLength) > int64(BlockBytes)-offset-HeaderBytes {
		return Fragment{}, 0, ErrInvalidBoundary
	}
	consumed := HeaderBytes + payloadLength
	if len(available) < consumed {
		return Fragment{}, 0, ErrShortInput
	}
	typ := Type(available[6])
	if requireKnownType && !validType(typ) {
		return Fragment{}, 0, ErrInvalidType
	}
	expected := storagecrc32c.Mask(storagecrc32c.Checksum(available[6:consumed]))
	if binary.LittleEndian.Uint32(available[:4]) != expected {
		return Fragment{}, 0, ErrChecksumMismatch
	}
	payload := make([]byte, payloadLength)
	copy(payload, available[HeaderBytes:HeaderBytes+payloadLength])
	return Fragment{Type: typ, Payload: payload}, consumed, nil
}

func validHeaderOffset(offset int64) bool {
	return offset >= 0 && offset <= BlockBytes-HeaderBytes
}

func validType(typ Type) bool {
	return typ >= Full && typ <= Last
}
