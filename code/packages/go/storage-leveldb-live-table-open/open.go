// Package storageleveldblivetableopen holds one manifest-bound LevelDB table
// at the exact extent recorded in the recovered live-file catalog.
package storageleveldblivetableopen

import (
	"errors"
	"io/fs"

	storageleveldbdatafileopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-data-file-open"
	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbtablecatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-catalog"
)

// ErrDeclaredSizeMismatch reports that the held regular table's observed size
// does not equal the unsigned extent in its manifest binding.
var ErrDeclaredSizeMismatch = errors.New("LevelDB live table: declared size does not match held file")

// Open owns the exact table selected by binding until the caller closes the
// returned file. It opens and stats the file but reads no content bytes. On a
// declared-size mismatch it closes the held file once and returns the size
// refusal, retaining that refusal if cleanup itself also reports an error.
func Open(directory fs.FS, binding storageleveldbtablecatalog.Table) (*storageleveldbdatafileopen.File, error) {
	file, err := storageleveldbdatafileopen.Open(directory, binding.Name, storageleveldbfilename.Table, binding.Number)
	if err != nil {
		return nil, err
	}
	if uint64(file.Size()) != binding.DeclaredSize {
		_ = file.Close()
		return nil, ErrDeclaredSizeMismatch
	}
	return file, nil
}
