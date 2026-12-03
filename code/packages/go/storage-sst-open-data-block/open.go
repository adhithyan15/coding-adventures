// Package storagesstopendatablock opens one bounded SST data block as an
// immutable validated restart block.
package storagesstopendatablock

import (
	"io"

	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstboundedblockread "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-bounded-block-read"
	storagesstrestartblock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-restart-block"
)

// Open reads and validates one complete uncompressed data block. A valid
// extent reaches reader at most once. The returned block owns its encoded
// payload and can produce independent cursors.
func Open(reader io.ReaderAt, handle storagesstblockhandle.Handle, regionEnd int64) (storagesstrestartblock.Block, error) {
	payload, err := storagesstboundedblockread.Read(reader, handle, regionEnd)
	if err != nil {
		return storagesstrestartblock.Block{}, err
	}
	return storagesstrestartblock.Open(payload)
}
