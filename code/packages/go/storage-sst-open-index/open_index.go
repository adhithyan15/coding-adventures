// Package storagesstopenindex opens and validates an SST table index while
// leaving the referenced metadata and data blocks unread.
package storagesstopenindex

import (
	"io"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storagesstblockextent "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-extent"
	storagesstblockhandle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-handle"
	storagesstblocktrailer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-block-trailer"
	storagesstdataextents "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-data-extents"
	storagesstopendirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-open-directory"
	storagessttabledirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-directory"
	storagessttableindex "github.com/adhithyan15/coding-adventures/code/packages/go/storage-sst-table-index"
)

// Entry maps one opaque index separator key to a checked data-block extent.
type Entry struct {
	Key    []byte
	Extent storagesstblockextent.Extent
}

// Index contains the validated file directory and data-index entries in their
// original physical input order.
type Index struct {
	Directory storagessttabledirectory.Directory
	Entries   []Entry
}

// Open reads the table footer and framed index block, then validates every
// referenced data extent before the metaindex. A successful call performs
// exactly two reads. Metaindex and data block contents are not read. Any
// failure returns the zero Index.
func Open(reader io.ReaderAt, fileSize int64) (Index, error) {
	directory, err := storagesstopendirectory.Open(reader, fileSize)
	if err != nil {
		return Index{}, err
	}
	framed := make([]byte, int(directory.Index.Length))
	if err := storageexactreadat.Read(reader, framed, directory.Index.Offset); err != nil {
		return Index{}, err
	}
	payload, err := storagesstblocktrailer.Decode(framed)
	if err != nil {
		return Index{}, err
	}
	decoded, err := storagessttableindex.Decode(payload)
	if err != nil {
		return Index{}, err
	}
	if len(decoded) == 0 {
		return Index{Directory: directory}, nil
	}
	handles := make([]storagesstblockhandle.Handle, len(decoded))
	for i := range decoded {
		handles[i] = decoded[i].Handle
	}
	extents, err := storagesstdataextents.Resolve(handles, directory.Metaindex.Offset)
	if err != nil {
		return Index{}, err
	}
	entries := make([]Entry, len(decoded))
	for i := range decoded {
		entries[i] = Entry{Key: decoded[i].Key, Extent: extents[i]}
	}
	return Index{Directory: directory, Entries: entries}, nil
}
