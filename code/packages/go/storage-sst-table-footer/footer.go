// Package storagessttablefooter encodes and decodes the fixed LevelDB table
// footer containing metaindex and index block handles.
package storagessttablefooter

import (
	"encoding/binary"
	"errors"
	"fmt"

	"github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
)

const (
	FooterSize              = 48
	handleRegionSize        = 40
	TableMagic       uint64 = 0xdb4775248b80fb57
)

var (
	ErrInvalidFooterLength = errors.New("SST table footer: length must be exactly 48 bytes")
	ErrInvalidMagic        = errors.New("SST table footer: magic value does not match")
	ErrNonzeroPadding      = errors.New("SST table footer: handle padding must be zero")
)

// Footer contains the metaindex and index block locations. Each stored size
// excludes the block trailer, as defined by the lower handle codec.
type Footer struct {
	Metaindex storagesstblockhandle.Handle
	Index     storagesstblockhandle.Handle
}

// Encode returns the canonical 48-byte footer. Handle varints are followed by
// zero padding and the fixed little-endian table magic.
func Encode(footer Footer) ([]byte, error) {
	metaindex, err := storagesstblockhandle.Encode(footer.Metaindex)
	if err != nil {
		return nil, fmt.Errorf("metaindex handle: %w", err)
	}
	index, err := storagesstblockhandle.Encode(footer.Index)
	if err != nil {
		return nil, fmt.Errorf("index handle: %w", err)
	}
	encoded := make([]byte, FooterSize)
	position := copy(encoded[:handleRegionSize], metaindex)
	copy(encoded[position:handleRegionSize], index)
	// make returns zero-filled padding through byte 39.
	binary.LittleEndian.PutUint64(encoded[handleRegionSize:], TableMagic)
	return encoded, nil
}

// Decode validates an exact fixed footer and returns its two scalar handles.
// It does not retain or mutate any input bytes.
func Decode(encoded []byte) (Footer, error) {
	if len(encoded) != FooterSize {
		return Footer{}, ErrInvalidFooterLength
	}
	if binary.LittleEndian.Uint64(encoded[handleRegionSize:]) != TableMagic {
		return Footer{}, ErrInvalidMagic
	}
	metaindex, metaindexBytes, err := storagesstblockhandle.Decode(encoded[:handleRegionSize])
	if err != nil {
		return Footer{}, fmt.Errorf("metaindex handle: %w", err)
	}
	index, indexBytes, err := storagesstblockhandle.Decode(encoded[metaindexBytes:handleRegionSize])
	if err != nil {
		return Footer{}, fmt.Errorf("index handle: %w", err)
	}
	paddingStart := metaindexBytes + indexBytes
	for _, value := range encoded[paddingStart:handleRegionSize] {
		if value != 0 {
			return Footer{}, ErrNonzeroPadding
		}
	}
	return Footer{Metaindex: metaindex, Index: index}, nil
}
