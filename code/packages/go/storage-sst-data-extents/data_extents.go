// Package storagesstdataextents validates ordered physical extents for SST
// data block handles.
package storagesstdataextents

import (
	"errors"

	storagesstblockextent "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
)

const MaxEntries = 16_384

var (
	ErrTooManyEntries = errors.New("SST data extents: too many handles")
	ErrExtentOrder    = errors.New("SST data extents: extents overlap or are out of order")
)

// Resolve returns detached checked extents in the same order as handles.
// It allows gaps and adjacency but refuses overlaps and descending locations.
// An error returns a nil result and no partial extents.
func Resolve(handles []storagesstblockhandle.Handle, regionEnd int64) ([]storagesstblockextent.Extent, error) {
	if regionEnd < 0 {
		return nil, storagesstblockextent.ErrInvalidRegionEnd
	}
	if len(handles) > MaxEntries {
		return nil, ErrTooManyEntries
	}
	if len(handles) == 0 {
		return nil, nil
	}
	extents := make([]storagesstblockextent.Extent, len(handles))
	for i, handle := range handles {
		extent, err := storagesstblockextent.Resolve(handle, regionEnd)
		if err != nil {
			return nil, err
		}
		if i > 0 && extents[i-1].End > extent.Offset {
			return nil, ErrExtentOrder
		}
		extents[i] = extent
	}
	return extents, nil
}
