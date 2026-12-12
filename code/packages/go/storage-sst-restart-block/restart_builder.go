package storagesstrestartblock

import (
	"bytes"
	"encoding/binary"
	"errors"
)

var ErrNilBuilder = errors.New("SST restart block: builder is nil")

// Builder incrementally owns one bounded block. Use NewBuilder to set its
// restart interval before calling Add. The zero value can still produce the
// canonical empty block through Snapshot. A builder is single-owner and is
// not safe for concurrent mutation. It retains packed entry bytes and only
// the most recently accepted key needed for prefix compression.
type Builder struct {
	restartInterval int
	data            []byte
	restartOffsets  []uint32
	previousKey     []byte
	entryCount      int
}

// NewBuilder creates an empty builder with a valid restart interval.
func NewBuilder(restartInterval int) (*Builder, error) {
	if restartInterval < 1 || restartInterval > MaxRestartInterval {
		return nil, ErrInvalidRestartInterval
	}
	return &Builder{restartInterval: restartInterval}, nil
}

// Add appends one opaque entry if its payload and the resulting restart footer
// fit the block limit. Validation and sizing complete before builder state is
// changed. The builder owns the bytes it retains from entry.
func (builder *Builder) Add(entry Entry) error {
	if builder == nil {
		return ErrNilBuilder
	}
	if builder.restartInterval < 1 || builder.restartInterval > MaxRestartInterval {
		return ErrInvalidRestartInterval
	}
	if builder.entryCount >= MaxEntries {
		return ErrTooManyEntries
	}
	if len(entry.Key) > MaxBlockBytes || len(entry.Value) > MaxBlockBytes {
		return ErrBlockTooLarge
	}

	index := builder.entryCount
	restart := index%builder.restartInterval == 0
	shared := 0
	if !restart {
		shared = commonPrefix(builder.previousKey, entry.Key)
	}
	suffixLength := len(entry.Key) - shared
	entrySize := encodedEntrySize(shared, suffixLength, len(entry.Value))
	restartCount := len(builder.restartOffsets)
	if restart {
		restartCount++
	}
	footerSize := restartTableSize(restartCount)
	if entrySize > MaxBlockBytes-footerSize-len(builder.data) {
		return ErrBlockTooLarge
	}

	var header [15]byte
	headerSize := binary.PutUvarint(header[:], uint64(shared))
	headerSize += binary.PutUvarint(header[headerSize:], uint64(suffixLength))
	headerSize += binary.PutUvarint(header[headerSize:], uint64(len(entry.Value)))
	// This local extension is infallible after the size check. The only
	// retained key history is a detached copy of the current entry's key.
	builder.data = append(builder.data, header[:headerSize]...)
	builder.data = append(builder.data, entry.Key[shared:]...)
	builder.data = append(builder.data, entry.Value...)
	if restart {
		builder.restartOffsets = append(builder.restartOffsets, uint32(len(builder.data)-entrySize))
	}
	builder.previousKey = bytes.Clone(entry.Key)
	builder.entryCount++
	return nil
}

// Snapshot returns a detached complete block matching Encode for the entries
// accepted so far. A zero-value builder returns the canonical empty block.
// Taking a snapshot never changes builder state.
func (builder *Builder) Snapshot() []byte {
	if builder == nil {
		return nil
	}
	restartCount := len(builder.restartOffsets)
	if restartCount == 0 {
		restartCount = 1
	}
	footerSize := restartTableSize(restartCount)
	result := make([]byte, len(builder.data)+footerSize)
	copy(result, builder.data)
	footerStart := len(builder.data)
	for index, offset := range builder.restartOffsets {
		binary.LittleEndian.PutUint32(result[footerStart+index*4:], offset)
	}
	binary.LittleEndian.PutUint32(result[len(result)-4:], uint32(restartCount))
	return result
}

func restartTableSize(restartCount int) int {
	return restartCount*4 + 4
}
