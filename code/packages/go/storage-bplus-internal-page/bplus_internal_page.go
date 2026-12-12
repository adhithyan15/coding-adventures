// Package storagebplusinternalpage stores one ordered B+ tree internal page.
package storagebplusinternalpage

import (
	"bytes"
	"encoding/binary"
	"errors"

	storagekeyvaluerecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-key-value-record"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

const (
	headerWidth                      = 16
	emptyInternalMinimumWidth        = 36
	separatorFixedWidth              = 20
	maximumPortableChildWire  uint64 = 9_007_199_254_740_991
)

var (
	ErrInternalWidth  = errors.New("B+ internal page width is invalid")
	ErrChildPage      = errors.New("B+ internal child page is invalid")
	ErrInternalHeader = errors.New("B+ internal header is invalid")
	ErrInternalSlot   = errors.New("B+ internal separator slot is removed")
	ErrKeyOrder       = errors.New("B+ internal keys are not strictly increasing")
)

// Separator names the right child of one separator key.
type Separator struct {
	Key       []byte
	RightPage int64
}

// Internal stores a leftmost child followed by ordered separators.
type Internal struct {
	LeftPage   int64
	Separators []Separator
}

func validChild(page int64) bool {
	return page >= 0 && uint64(page) < maximumPortableChildWire
}

// Encode returns a detached canonical DBSP page. Refusals return nil.
func Encode(width int64, node Internal) ([]byte, error) {
	if width < emptyInternalMinimumWidth || width > storagepagelayout.MaxPageBytes {
		return nil, ErrInternalWidth
	}
	if !validChild(node.LeftPage) {
		return nil, ErrChildPage
	}
	if int64(len(node.Separators)) > (width-emptyInternalMinimumWidth)/separatorFixedWidth {
		return nil, storageslottedpage.ErrPageFull
	}
	remaining := int(width - emptyInternalMinimumWidth - separatorFixedWidth*int64(len(node.Separators)))
	for i, separator := range node.Separators {
		if i > 0 && bytes.Compare(node.Separators[i-1].Key, separator.Key) >= 0 {
			return nil, ErrKeyOrder
		}
		if !validChild(separator.RightPage) {
			return nil, ErrChildPage
		}
		if len(separator.Key) > remaining {
			return nil, storageslottedpage.ErrPageFull
		}
		remaining -= len(separator.Key)
	}

	header := make([]byte, headerWidth)
	copy(header[:4], "DBBI")
	header[4] = 1
	binary.LittleEndian.PutUint64(header[8:16], uint64(node.LeftPage)+1)
	slots := make([]storageslottedpage.Slot, len(node.Separators)+1)
	slots[0] = storageslottedpage.Slot{Live: true, Data: header}
	for i, separator := range node.Separators {
		value := make([]byte, 8)
		binary.LittleEndian.PutUint64(value, uint64(separator.RightPage)+1)
		record, err := storagekeyvaluerecord.Encode(separator.Key, value)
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

// Decode validates a canonical internal page and returns owned separator keys.
func Decode(page []byte) (Internal, error) {
	if int64(len(page)) < emptyInternalMinimumWidth || int64(len(page)) > storagepagelayout.MaxPageBytes {
		return Internal{}, ErrInternalWidth
	}
	slots, err := storageslottedpage.Decode(page)
	if err != nil {
		return Internal{}, err
	}
	if len(slots) == 0 || !slots[0].Live || len(slots[0].Data) != headerWidth {
		return Internal{}, ErrInternalHeader
	}
	header := slots[0].Data
	if string(header[:4]) != "DBBI" || header[4] != 1 || header[5] != 0 || header[6] != 0 || header[7] != 0 {
		return Internal{}, ErrInternalHeader
	}
	leftWire := binary.LittleEndian.Uint64(header[8:16])
	leftPage, ok := childFromWire(leftWire)
	if !ok {
		return Internal{}, ErrChildPage
	}
	var separators []Separator
	if len(slots) > 1 {
		separators = make([]Separator, len(slots)-1)
	}
	for i, slot := range slots[1:] {
		if !slot.Live {
			return Internal{}, ErrInternalSlot
		}
		key, value, err := storagekeyvaluerecord.Decode(slot.Data)
		if err != nil {
			return Internal{}, err
		}
		if i > 0 && bytes.Compare(separators[i-1].Key, key) >= 0 {
			return Internal{}, ErrKeyOrder
		}
		if len(value) != 8 {
			return Internal{}, ErrChildPage
		}
		rightPage, ok := childFromWire(binary.LittleEndian.Uint64(value))
		if !ok {
			return Internal{}, ErrChildPage
		}
		separators[i] = Separator{Key: key, RightPage: rightPage}
	}
	return Internal{LeftPage: leftPage, Separators: separators}, nil
}

func childFromWire(wire uint64) (int64, bool) {
	if wire == 0 || wire > maximumPortableChildWire {
		return 0, false
	}
	return int64(wire - 1), true
}
