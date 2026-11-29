// Package storagebplusrootpage stores an optional B+ root identity in one catalog page.
package storagebplusrootpage

import (
	"encoding/binary"
	"errors"

	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
)

const (
	minimumPageWidth int64  = 32
	payloadWidth            = 16
	frameWidth              = 32
	maximumPageWire  uint64 = 9_007_199_254_740_991
)

var (
	ErrRootWidth   = errors.New("B+ root catalog page width is invalid")
	ErrRootID      = errors.New("B+ root page ID is invalid")
	ErrRootPadding = errors.New("B+ root catalog page padding is nonzero")
	ErrRootHeader  = errors.New("B+ root catalog frame payload is invalid")
)

// Root distinguishes an uninitialized catalog from a root at page zero.
type Root struct {
	Present bool
	PageID  int64
}

// Encode returns a detached fixed-width catalog page containing pageID.
func Encode(width int64, pageID int64) ([]byte, error) {
	if width < minimumPageWidth || width > storagepagelayout.MaxPageBytes {
		return nil, ErrRootWidth
	}
	if pageID < 0 || uint64(pageID) >= maximumPageWire {
		return nil, ErrRootID
	}
	payload := make([]byte, payloadWidth)
	copy(payload[:4], "DBRT")
	payload[4] = 1
	binary.LittleEndian.PutUint64(payload[8:16], uint64(pageID)+1)
	frame, err := storagerecordframe.Encode(payload)
	if err != nil {
		return nil, err
	}
	page := make([]byte, int(width))
	copy(page[:frameWidth], frame)
	return page, nil
}

// Decode returns the initialized root or the zero Root for an all-zero page.
func Decode(page []byte) (Root, error) {
	width := int64(len(page))
	if width < minimumPageWidth || width > storagepagelayout.MaxPageBytes {
		return Root{}, ErrRootWidth
	}
	for _, value := range page[frameWidth:] {
		if value != 0 {
			return Root{}, ErrRootPadding
		}
	}
	prefix := page[:frameWidth]
	allZero := true
	for _, value := range prefix {
		if value != 0 {
			allZero = false
			break
		}
	}
	if allZero {
		return Root{}, nil
	}
	payload, err := storagerecordframe.Decode(prefix)
	if err != nil {
		return Root{}, err
	}
	if len(payload) != payloadWidth || string(payload[:4]) != "DBRT" || payload[4] != 1 || payload[5] != 0 || payload[6] != 0 || payload[7] != 0 {
		return Root{}, ErrRootHeader
	}
	wire := binary.LittleEndian.Uint64(payload[8:16])
	if wire == 0 || wire > maximumPageWire {
		return Root{}, ErrRootID
	}
	return Root{Present: true, PageID: int64(wire - 1)}, nil
}
