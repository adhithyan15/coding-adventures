// Package storagebplusleafpage encodes one ordered B+ tree leaf in a canonical
// fixed-width slotted page.
package storagebplusleafpage

import (
	"bytes"
	"encoding/binary"
	"errors"

	storagekeyvaluerecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-key-value-record"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

const (
	NoNextPage            int64  = -1
	headerWidth                  = 16
	emptyLeafMinimumWidth        = 36
	entryFixedWidth              = 12
	maximumPortableLink   uint64 = 9_007_199_254_740_991
)

var (
	ErrLeafWidth  = errors.New("B+ leaf page width is invalid")
	ErrNextPage   = errors.New("B+ leaf next page is invalid")
	ErrLeafHeader = errors.New("B+ leaf header is invalid")
	ErrLeafSlot   = errors.New("B+ leaf entry slot is removed")
	ErrKeyOrder   = errors.New("B+ leaf keys are not strictly increasing")
)

// Entry stores one opaque key and value pair.
type Entry struct {
	Key   []byte
	Value []byte
}

// Leaf is one persisted leaf and its optional successor page ID.
type Leaf struct {
	NextPage int64
	Entries  []Entry
}

// Encode returns a detached canonical page image. Refusals return nil.
func Encode(width int64, leaf Leaf) ([]byte, error) {
	if width < emptyLeafMinimumWidth || width > storagepagelayout.MaxPageBytes {
		return nil, ErrLeafWidth
	}
	if leaf.NextPage != NoNextPage && (leaf.NextPage < 0 || uint64(leaf.NextPage) >= maximumPortableLink) {
		return nil, ErrNextPage
	}
	if int64(len(leaf.Entries)) > (width-emptyLeafMinimumWidth)/entryFixedWidth {
		return nil, storageslottedpage.ErrPageFull
	}
	remaining := int(width - emptyLeafMinimumWidth - entryFixedWidth*int64(len(leaf.Entries)))
	for i, entry := range leaf.Entries {
		if i > 0 && bytes.Compare(leaf.Entries[i-1].Key, entry.Key) >= 0 {
			return nil, ErrKeyOrder
		}
		if len(entry.Key) > remaining || len(entry.Value) > remaining-len(entry.Key) {
			return nil, storageslottedpage.ErrPageFull
		}
		remaining -= len(entry.Key) + len(entry.Value)
	}

	header := make([]byte, headerWidth)
	copy(header[:4], "DBBL")
	header[4] = 1
	if leaf.NextPage != NoNextPage {
		binary.LittleEndian.PutUint64(header[8:16], uint64(leaf.NextPage)+1)
	}
	slots := make([]storageslottedpage.Slot, len(leaf.Entries)+1)
	slots[0] = storageslottedpage.Slot{Live: true, Data: header}
	for i, entry := range leaf.Entries {
		record, err := storagekeyvaluerecord.Encode(entry.Key, entry.Value)
		if err != nil {
			return nil, err
		}
		slots[i+1] = storageslottedpage.Slot{Live: true, Data: record}
	}
	page, err := storageslottedpage.Encode(width, slots)
	if err != nil {
		return nil, err
	}
	return page, nil
}

// Decode validates one leaf page and returns detached keys and values.
func Decode(page []byte) (Leaf, error) {
	if int64(len(page)) < emptyLeafMinimumWidth || int64(len(page)) > storagepagelayout.MaxPageBytes {
		return Leaf{}, ErrLeafWidth
	}
	slots, err := storageslottedpage.Decode(page)
	if err != nil {
		return Leaf{}, err
	}
	if len(slots) == 0 || !slots[0].Live || len(slots[0].Data) != headerWidth {
		return Leaf{}, ErrLeafHeader
	}
	header := slots[0].Data
	if string(header[:4]) != "DBBL" || header[4] != 1 || header[5] != 0 || header[6] != 0 || header[7] != 0 {
		return Leaf{}, ErrLeafHeader
	}
	link := binary.LittleEndian.Uint64(header[8:16])
	if link > maximumPortableLink {
		return Leaf{}, ErrNextPage
	}
	nextPage := NoNextPage
	if link != 0 {
		nextPage = int64(link - 1)
	}
	var entries []Entry
	if len(slots) > 1 {
		entries = make([]Entry, len(slots)-1)
	}
	for i, slot := range slots[1:] {
		if !slot.Live {
			return Leaf{}, ErrLeafSlot
		}
		key, value, err := storagekeyvaluerecord.Decode(slot.Data)
		if err != nil {
			return Leaf{}, err
		}
		if i > 0 && bytes.Compare(entries[i-1].Key, key) >= 0 {
			return Leaf{}, ErrKeyOrder
		}
		entries[i] = Entry{Key: key, Value: value}
	}
	return Leaf{NextPage: nextPage, Entries: entries}, nil
}
