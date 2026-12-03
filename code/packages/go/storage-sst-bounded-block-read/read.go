// Package storagesstboundedblockread reads one framed SST block inside a
// caller-selected file region and validates its uncompressed trailer.
package storagesstboundedblockread

import (
	"io"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storagesstblockextent "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
)

var (
	ErrNilReader       = storageexactreadat.ErrNilReader
	ErrShortRead       = storageexactreadat.ErrShortRead
	ErrInvalidReadSize = storageexactreadat.ErrInvalidReadSize
)

// Read resolves handle within regionEnd, reads its complete framed extent
// with one ReaderAt call, and validates the block trailer. A complete read
// accompanied by io.EOF is accepted. A failed read or decode returns no bytes.
func Read(reader io.ReaderAt, handle storagesstblockhandle.Handle, regionEnd int64) ([]byte, error) {
	if reader == nil {
		return nil, ErrNilReader
	}
	extent, err := storagesstblockextent.Resolve(handle, regionEnd)
	if err != nil {
		return nil, err
	}
	framed := make([]byte, int(extent.Length))
	if err := storageexactreadat.Read(reader, framed, extent.Offset); err != nil {
		return nil, err
	}
	return storagesstblocktrailer.Decode(framed)
}
