// Package storagesstrestartblock encodes the payload of a LevelDB-style
// uncompressed restart block.
package storagesstrestartblock

import (
	"encoding/binary"
	"errors"
)

const (
	// MaxRestartInterval is the largest accepted distance between restart keys.
	MaxRestartInterval = 16_384
	// MaxEntries is the largest number of key/value pairs accepted in a block.
	MaxEntries = 16_384
	// MaxBlockBytes includes entry bytes, restart offsets, and the restart count.
	MaxBlockBytes = 1_048_576
)

var (
	ErrInvalidRestartInterval = errors.New("SST restart block: interval must be between 1 and 16,384")
	ErrTooManyEntries         = errors.New("SST restart block: entry count exceeds 16,384")
	ErrBlockTooLarge          = errors.New("SST restart block: encoded block exceeds 1,048,576 bytes")
)

// Entry is one opaque key/value pair. Encode preserves the supplied order.
type Entry struct {
	Key   []byte
	Value []byte
}

// Encode writes entries as prefix-compressed key/value pairs followed by a
// little-endian restart table. The caller owns the returned bytes. Keys and
// values remain borrowed only for the duration of this call.
func Encode(entries []Entry, restartInterval int) ([]byte, error) {
	if restartInterval < 1 || restartInterval > MaxRestartInterval {
		return nil, ErrInvalidRestartInterval
	}
	if len(entries) > MaxEntries {
		return nil, ErrTooManyEntries
	}
	totalSize, restartCount, err := encodedSize(entries, restartInterval)
	if err != nil {
		return nil, err
	}
	block := make([]byte, totalSize)
	footerStart := totalSize - restartCount*4 - 4
	position := 0
	for index, entry := range entries {
		if index%restartInterval == 0 {
			restartIndex := index / restartInterval
			binary.LittleEndian.PutUint32(block[footerStart+restartIndex*4:], uint32(position))
		}
		shared := 0
		if index%restartInterval != 0 {
			shared = commonPrefix(entries[index-1].Key, entry.Key)
		}
		unshared := len(entry.Key) - shared
		position += binary.PutUvarint(block[position:], uint64(shared))
		position += binary.PutUvarint(block[position:], uint64(unshared))
		position += binary.PutUvarint(block[position:], uint64(len(entry.Value)))
		position += copy(block[position:], entry.Key[shared:])
		position += copy(block[position:], entry.Value)
	}
	binary.LittleEndian.PutUint32(block[totalSize-4:], uint32(restartCount))
	return block, nil
}

func encodedSize(entries []Entry, restartInterval int) (int, int, error) {
	// Empty blocks still contain one restart at byte offset zero.
	restartCount := 1
	if len(entries) > 0 {
		restartCount = (len(entries)-1)/restartInterval + 1
	}
	size := restartCount*4 + 4
	for index, entry := range entries {
		if len(entry.Key) > MaxBlockBytes || len(entry.Value) > MaxBlockBytes {
			return 0, 0, ErrBlockTooLarge
		}
		shared := 0
		if index%restartInterval != 0 {
			shared = commonPrefix(entries[index-1].Key, entry.Key)
		}
		unshared := len(entry.Key) - shared
		valueLength := len(entry.Value)
		entrySize := encodedEntrySize(shared, unshared, valueLength)
		if entrySize > MaxBlockBytes-size {
			return 0, 0, ErrBlockTooLarge
		}
		size += entrySize
	}
	return size, restartCount, nil
}

func encodedEntrySize(shared, suffixLength, valueLength int) int {
	return varint32Size(uint32(shared)) + varint32Size(uint32(suffixLength)) +
		varint32Size(uint32(valueLength)) + suffixLength + valueLength
}

func commonPrefix(left, right []byte) int {
	limit := len(left)
	if len(right) < limit {
		limit = len(right)
	}
	index := 0
	for index < limit && left[index] == right[index] {
		index++
	}
	return index
}

func varint32Size(value uint32) int {
	size := 1
	for value >= 0x80 {
		value >>= 7
		size++
	}
	return size
}
