package storagesstrestartblock

import (
	"bytes"
	"encoding/binary"
	"errors"
)

var (
	ErrInvalidRestartTable = errors.New("SST restart block: invalid restart table")
	ErrInvalidEntryHeader  = errors.New("SST restart block: invalid entry header")
	ErrInvalidPrefix       = errors.New("SST restart block: invalid shared prefix")
	ErrEntryExtent         = errors.New("SST restart block: entry exceeds data region")
)

// Block is an immutable, fully validated restart block. Its zero value is an
// empty block. Open owns a detached copy of the supplied bytes.
type Block struct {
	data         []byte
	entriesEnd   int
	entryCount   int
	restartCount int
}

// Open validates the footer and every entry before admitting a readable
// block. It checks encoded bounds before copying or allocating metadata.
func Open(encoded []byte) (Block, error) {
	if len(encoded) > MaxBlockBytes {
		return Block{}, ErrBlockTooLarge
	}
	if len(encoded) < 8 {
		return Block{}, ErrInvalidRestartTable
	}

	restartCount := binary.LittleEndian.Uint32(encoded[len(encoded)-4:])
	if restartCount == 0 || restartCount > MaxEntries {
		return Block{}, ErrInvalidRestartTable
	}
	// Compare in uint64 before converting to int, which also makes the check
	// safe on 32-bit platforms.
	tableBytes := uint64(restartCount)*4 + 4
	if tableBytes > uint64(len(encoded)) {
		return Block{}, ErrInvalidRestartTable
	}
	entriesEnd := len(encoded) - int(tableBytes)
	offsets := make([]uint32, int(restartCount))
	for index := range offsets {
		offset := binary.LittleEndian.Uint32(encoded[entriesEnd+index*4:])
		if index == 0 {
			if offset != 0 {
				return Block{}, ErrInvalidRestartTable
			}
		} else if offset <= offsets[index-1] {
			return Block{}, ErrInvalidRestartTable
		}
		if uint64(offset) >= uint64(entriesEnd) && !(entriesEnd == 0 && restartCount == 1 && offset == 0) {
			return Block{}, ErrInvalidRestartTable
		}
		offsets[index] = offset
	}
	if entriesEnd == 0 && restartCount != 1 {
		return Block{}, ErrInvalidRestartTable
	}
	if entriesEnd == 0 {
		return Block{data: bytes.Clone(encoded), entriesEnd: 0, entryCount: 0, restartCount: 1}, nil
	}

	entryCount, err := validateEntries(encoded[:entriesEnd], offsets)
	if err != nil {
		return Block{}, err
	}
	return Block{
		data:         bytes.Clone(encoded),
		entriesEnd:   entriesEnd,
		entryCount:   entryCount,
		restartCount: int(restartCount),
	}, nil
}

// EntryCount returns the validated number of encoded entries without creating
// a cursor or reconstructing any keys. The zero Block reports zero.
func (block Block) EntryCount() int {
	return block.entryCount
}

// RestartCount returns the number of offsets in the validated restart table.
// A canonical empty block reports one, while a zero Block reports zero.
func (block Block) RestartCount() int {
	return block.restartCount
}

func validateEntries(data []byte, restarts []uint32) (int, error) {
	position := 0
	restartIndex := 0
	entryCount := 0
	previousKeyLength := 0
	for position < len(data) {
		if entryCount >= MaxEntries {
			return 0, ErrTooManyEntries
		}
		isRestart := restartIndex < len(restarts) && uint64(restarts[restartIndex]) == uint64(position)
		if restartIndex < len(restarts) && uint64(restarts[restartIndex]) < uint64(position) {
			return 0, ErrInvalidRestartTable
		}
		shared, next, ok := readVarint32(data, position)
		if !ok {
			return 0, ErrInvalidEntryHeader
		}
		position = next
		suffixLength, next, ok := readVarint32(data, position)
		if !ok {
			return 0, ErrInvalidEntryHeader
		}
		position = next
		valueLength, next, ok := readVarint32(data, position)
		if !ok {
			return 0, ErrInvalidEntryHeader
		}
		position = next
		if isRestart && shared != 0 {
			return 0, ErrInvalidPrefix
		}
		if uint64(shared) > uint64(previousKeyLength) {
			return 0, ErrInvalidPrefix
		}
		remaining := uint64(len(data) - position)
		if uint64(suffixLength) > remaining || uint64(valueLength) > remaining-uint64(suffixLength) {
			return 0, ErrEntryExtent
		}
		position += int(suffixLength) + int(valueLength)
		previousKeyLength = int(shared + suffixLength)
		entryCount++
		if isRestart {
			restartIndex++
		}
	}
	if restartIndex != len(restarts) {
		return 0, ErrInvalidRestartTable
	}
	return entryCount, nil
}

func readVarint32(data []byte, position int) (uint32, int, bool) {
	var value uint32
	for index := 0; index < 5; index++ {
		if position >= len(data) {
			return 0, position, false
		}
		current := data[position]
		position++
		if index == 4 && current > 0x0f {
			return 0, position, false
		}
		value |= uint32(current&0x7f) << (7 * index)
		if current&0x80 == 0 {
			if varint32Size(value) != index+1 {
				return 0, position, false
			}
			return value, position, true
		}
	}
	return 0, position, false
}

// Cursor walks one Block in stored order. A cursor has a single owner; create
// another cursor with Block.Cursor for concurrent independent readers.
type Cursor struct {
	data        []byte
	entriesEnd  int
	position    int
	previousKey []byte
}

// Cursor returns an independent cursor positioned at the first entry.
func (block Block) Cursor() *Cursor {
	return &Cursor{
		data:       block.data,
		entriesEnd: block.entriesEnd,
	}
}

// Next returns the next entry with detached key and value bytes. Once the end
// is reached, every later call returns the zero entry and false.
func (cursor *Cursor) Next() (Entry, bool) {
	if cursor == nil || cursor.position >= cursor.entriesEnd {
		return Entry{}, false
	}
	shared, position, _ := readVarint32(cursor.data[:cursor.entriesEnd], cursor.position)
	suffixLength, position, _ := readVarint32(cursor.data[:cursor.entriesEnd], position)
	valueLength, position, _ := readVarint32(cursor.data[:cursor.entriesEnd], position)
	keyEnd := position + int(suffixLength)
	key := append(cursor.previousKey[:int(shared)], cursor.data[position:keyEnd]...)
	valueEnd := keyEnd + int(valueLength)
	value := bytes.Clone(cursor.data[keyEnd:valueEnd])
	cursor.position = valueEnd
	cursor.previousKey = key
	return Entry{Key: bytes.Clone(key), Value: value}, true
}
