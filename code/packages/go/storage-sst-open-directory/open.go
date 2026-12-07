// Package storagesstopendirectory reads and validates the fixed footer at the
// end of an SST table without reading any referenced blocks.
package storagesstopendirectory

import (
	"io"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storagessttabledirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-directory"
	storagessttablefooter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-footer"
)

// Open reads the fixed table footer from the end of a file, decodes it, and
// resolves its metadata block extents. It issues one 48-byte tail read after
// nil-reader and minimum-file-size checks. It does not read any block data.
// Any failure returns the zero Directory and preserves the lower error.
func Open(reader io.ReaderAt, fileSize int64) (storagessttabledirectory.Directory, error) {
	if reader == nil {
		return storagessttabledirectory.Directory{}, storageexactreadat.ErrNilReader
	}
	if fileSize < storagessttablefooter.FooterSize {
		return storagessttabledirectory.Directory{}, storagessttabledirectory.ErrTableTooShort
	}
	footerOffset := fileSize - storagessttablefooter.FooterSize
	var rawFooter [storagessttablefooter.FooterSize]byte
	if err := storageexactreadat.Read(reader, rawFooter[:], footerOffset); err != nil {
		return storagessttabledirectory.Directory{}, err
	}
	footer, err := storagessttablefooter.Decode(rawFooter[:])
	if err != nil {
		return storagessttabledirectory.Directory{}, err
	}
	return storagessttabledirectory.Resolve(footer, fileSize)
}
