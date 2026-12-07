// Package storagesstblocktrailer frames a bounded block payload with the
// uncompressed LevelDB-style compression byte and masked CRC-32C checksum.
package storagesstblocktrailer

import (
	"encoding/binary"
	"errors"
	"math/bits"

	"github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c"
)

const (
	// MaxPayloadBytes bounds the opaque block payload at one mebibyte.
	MaxPayloadBytes = 1_048_576
	// CompressionTypeUncompressed is the only compression mode in this codec.
	CompressionTypeUncompressed byte   = 0
	trailerBytes                       = 5
	checksumMask                uint32 = 0xa282ead8
)

var (
	ErrShortInput       = errors.New("SST block trailer: input is shorter than five bytes")
	ErrPayloadTooLarge  = errors.New("SST block trailer: payload exceeds 1,048,576 bytes")
	ErrUnsupportedType  = errors.New("SST block trailer: only uncompressed type 0 is supported")
	ErrChecksumMismatch = errors.New("SST block trailer: masked CRC-32C does not match")
)

// FramedSize reports the payload length plus its five-byte uncompressed
// trailer. It checks the payload bound before adding the trailer width.
func FramedSize(payloadBytes uint64) (uint64, error) {
	if payloadBytes > MaxPayloadBytes {
		return 0, ErrPayloadTooLarge
	}
	return payloadBytes + trailerBytes, nil
}

// Encode appends the uncompressed type byte and masked CRC-32C trailer to an
// opaque payload. The returned bytes are detached from payload.
func Encode(payload []byte) ([]byte, error) {
	framedSize, err := FramedSize(uint64(len(payload)))
	if err != nil {
		return nil, err
	}
	framed := make([]byte, int(framedSize))
	copy(framed, payload)
	framed[len(payload)] = CompressionTypeUncompressed
	checksum := maskChecksum(storagecrc32c.Checksum(framed[:len(payload)+1]))
	binary.LittleEndian.PutUint32(framed[len(payload)+1:], checksum)
	return framed, nil
}

// Decode validates an uncompressed trailer and returns a detached payload.
// Errors return no payload. The checks proceed from total length and size to
// compression type and then checksum.
func Decode(framed []byte) ([]byte, error) {
	if len(framed) < trailerBytes {
		return nil, ErrShortInput
	}
	payloadLength := len(framed) - trailerBytes
	if payloadLength > MaxPayloadBytes {
		return nil, ErrPayloadTooLarge
	}
	payload := framed[:payloadLength]
	typeByte := framed[payloadLength]
	if typeByte != CompressionTypeUncompressed {
		return nil, ErrUnsupportedType
	}
	expected := maskChecksum(storagecrc32c.Checksum(framed[:payloadLength+1]))
	stored := binary.LittleEndian.Uint32(framed[payloadLength+1:])
	if stored != expected {
		return nil, ErrChecksumMismatch
	}
	decoded := make([]byte, len(payload))
	copy(decoded, payload)
	return decoded, nil
}

func maskChecksum(checksum uint32) uint32 {
	return bits.RotateLeft32(checksum, -15) + checksumMask
}
