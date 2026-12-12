// Package storageslottedpage encodes and decodes fixed-width slotted pages.
// Directory ordinals are stable; tombstones consume no payload space.
package storageslottedpage

import (
	"encoding/binary"
	"errors"

	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
)

const (
	headerBytes         = 12
	directoryEntryBytes = 8
	pageVersion         = 1
)

var (
	ErrPageWidth      = errors.New("slotted page width is invalid")
	ErrSlotCount      = errors.New("slotted page directory does not fit")
	ErrRemovedPayload = errors.New("removed slot has a payload")
	ErrPageFull       = errors.New("slotted page payload does not fit")
	ErrPageMagic      = errors.New("slotted page magic is invalid")
	ErrPageVersion    = errors.New("slotted page version is unsupported")
	ErrReserved       = errors.New("slotted page reserved bytes are nonzero")
	ErrSlotPlacement  = errors.New("slotted page entry is not canonically packed")
	ErrPageGap        = errors.New("slotted page unused gap is nonzero")
)

// Slot is one stable directory ordinal. A non-live slot is a tombstone and
// must carry no bytes. A live slot may contain an empty record.
type Slot struct {
	Live bool
	Data []byte
}

// Encode writes a canonical slotted page of width bytes. Refusals return nil.
func Encode(width int64, slots []Slot) ([]byte, error) {
	if width < headerBytes || width > storagepagelayout.MaxPageBytes {
		return nil, ErrPageWidth
	}
	availableEntries := (uint64(width) - headerBytes) / directoryEntryBytes
	if uint64(len(slots)) > availableEntries {
		return nil, ErrSlotCount
	}
	pageWidth := int(width)
	directoryEnd := headerBytes + len(slots)*directoryEntryBytes
	page := make([]byte, pageWidth)
	copy(page[:4], "DBSP")
	page[4] = pageVersion
	binary.LittleEndian.PutUint32(page[8:12], uint32(len(slots)))

	payloadEnd := pageWidth
	for ordinal, slot := range slots {
		entry := headerBytes + ordinal*directoryEntryBytes
		if !slot.Live {
			if len(slot.Data) != 0 {
				return nil, ErrRemovedPayload
			}
			continue
		}
		if len(slot.Data) > payloadEnd-directoryEnd {
			return nil, ErrPageFull
		}
		payloadEnd -= len(slot.Data)
		binary.LittleEndian.PutUint32(page[entry:entry+4], uint32(payloadEnd))
		binary.LittleEndian.PutUint32(page[entry+4:entry+8], uint32(len(slot.Data)))
		copy(page[payloadEnd:payloadEnd+len(slot.Data)], slot.Data)
	}
	return page, nil
}

// Decode validates one canonical page and returns detached slot payloads.
// Refusals return nil.
func Decode(page []byte) ([]Slot, error) {
	width := len(page)
	if width < headerBytes || int64(width) > storagepagelayout.MaxPageBytes {
		return nil, ErrPageWidth
	}
	if string(page[:4]) != "DBSP" {
		return nil, ErrPageMagic
	}
	if page[4] != pageVersion {
		return nil, ErrPageVersion
	}
	if page[5] != 0 || page[6] != 0 || page[7] != 0 {
		return nil, ErrReserved
	}
	count := uint64(binary.LittleEndian.Uint32(page[8:12]))
	if count > (uint64(width)-headerBytes)/directoryEntryBytes {
		return nil, ErrSlotCount
	}
	directoryEnd := headerBytes + int(count)*directoryEntryBytes
	slots := make([]Slot, int(count))
	payloadEnd := uint64(width)
	for ordinal := range slots {
		entry := headerBytes + ordinal*directoryEntryBytes
		offset := uint64(binary.LittleEndian.Uint32(page[entry : entry+4]))
		length := uint64(binary.LittleEndian.Uint32(page[entry+4 : entry+8]))
		if offset == 0 && length == 0 {
			continue
		}
		// The directory-fit check and each accepted subtraction keep payloadEnd
		// at or beyond directoryEnd, so this subtraction is bounded.
		if length > payloadEnd-uint64(directoryEnd) {
			return nil, ErrSlotPlacement
		}
		packedOffset := payloadEnd - length
		if offset != packedOffset {
			return nil, ErrSlotPlacement
		}
		start := int(offset)
		end := start + int(length)
		slots[ordinal] = Slot{Live: true, Data: append([]byte(nil), page[start:end]...)}
		payloadEnd = packedOffset
	}
	for _, value := range page[directoryEnd:int(payloadEnd)] {
		if value != 0 {
			return nil, ErrPageGap
		}
	}
	if len(slots) == 0 {
		return nil, nil
	}
	return slots, nil
}
