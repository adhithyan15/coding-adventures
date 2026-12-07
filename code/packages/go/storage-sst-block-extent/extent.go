// Package storagesstblockextent resolves a canonical SST block handle into a
// checked byte range inside a caller-selected file region.
package storagesstblockextent

import (
	"errors"
	"fmt"

	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
)

var (
	ErrInvalidRegionEnd = errors.New("SST block extent: region end is negative")
	ErrOutsideRegion    = errors.New("SST block extent: block lies outside region")
)

// Extent is the signed half-open byte range occupied by a framed block.
// Length includes the five-byte uncompressed block trailer.
type Extent struct {
	Offset int64
	Length int64
	End    int64
}

// Resolve validates handle and frames its payload size with the SST trailer,
// then checks that the complete range fits before regionEnd. Equality at the
// exclusive end is permitted. The function performs no reads or allocations.
// Every failure returns the zero Extent.
func Resolve(handle storagesstblockhandle.Handle, regionEnd int64) (Extent, error) {
	if regionEnd < 0 {
		return Extent{}, ErrInvalidRegionEnd
	}
	if handle.Offset == storagesstblockhandle.Unset {
		return Extent{}, fmt.Errorf("%w: offset", storagesstblockhandle.ErrUnsetField)
	}
	if handle.Size == storagesstblockhandle.Unset {
		return Extent{}, fmt.Errorf("%w: size", storagesstblockhandle.ErrUnsetField)
	}
	length, err := storagesstblocktrailer.FramedSize(handle.Size)
	if err != nil {
		return Extent{}, err
	}
	end := uint64(regionEnd)
	if handle.Offset > end {
		return Extent{}, ErrOutsideRegion
	}
	room := end - handle.Offset
	if length > room {
		return Extent{}, ErrOutsideRegion
	}
	// Since Offset <= regionEnd and length <= regionEnd-Offset, both the
	// conversion and addition are now bounded by MaxInt64.
	start := int64(handle.Offset)
	framedLength := int64(length)
	return Extent{Offset: start, Length: framedLength, End: start + framedLength}, nil
}
