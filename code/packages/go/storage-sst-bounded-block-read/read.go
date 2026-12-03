// Package storagesstboundedblockread reads one framed SST block inside a
// caller-selected file region and validates its uncompressed trailer.
package storagesstboundedblockread

import (
	"errors"
	"io"

	storagesstblockextent "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
)

var (
	ErrNilReader       = errors.New("SST block read: ReaderAt is nil")
	ErrShortRead       = errors.New("SST block read: ReaderAt returned a short read without an error")
	ErrInvalidReadSize = errors.New("SST block read: ReaderAt returned an invalid byte count")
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
	readBytes, readErr := reader.ReadAt(framed, extent.Offset)
	if readBytes < 0 || readBytes > len(framed) {
		return nil, ErrInvalidReadSize
	}
	if readBytes != len(framed) {
		if readErr != nil {
			return nil, readErr
		}
		return nil, ErrShortRead
	}
	if readErr != nil && readErr != io.EOF {
		return nil, readErr
	}
	return storagesstblocktrailer.Decode(framed)
}
