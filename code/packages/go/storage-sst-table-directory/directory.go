// Package storagessttabledirectory validates the metaindex and index extents
// described by a decoded SST table footer.
package storagessttabledirectory

import (
	"errors"

	storagesstblockextent "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent"
	storagessttablefooter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer"
)

var (
	ErrTableTooShort  = errors.New("SST table directory: file is shorter than its footer")
	ErrDirectoryOrder = errors.New("SST table directory: metaindex overlaps or follows index")
)

// Directory records the fixed footer position and its two validated block
// extents. The blocks are ordered, with an optional gap between them.
type Directory struct {
	FooterOffset int64
	Metaindex    storagesstblockextent.Extent
	Index        storagesstblockextent.Extent
}

// Resolve checks that footer handles describe ordered block extents before
// the fixed footer at the end of a table file. It reads no bytes and returns
// a zero Directory on every error.
func Resolve(footer storagessttablefooter.Footer, fileSize int64) (Directory, error) {
	if fileSize < storagessttablefooter.FooterSize {
		return Directory{}, ErrTableTooShort
	}
	footerOffset := fileSize - storagessttablefooter.FooterSize
	metaindex, err := storagesstblockextent.Resolve(footer.Metaindex, footerOffset)
	if err != nil {
		return Directory{}, err
	}
	index, err := storagesstblockextent.Resolve(footer.Index, footerOffset)
	if err != nil {
		return Directory{}, err
	}
	if metaindex.End > index.Offset {
		return Directory{}, ErrDirectoryOrder
	}
	return Directory{FooterOffset: footerOffset, Metaindex: metaindex, Index: index}, nil
}
