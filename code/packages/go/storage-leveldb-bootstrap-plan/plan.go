// Package storageleveldbbootstrapplan composes a detached initial LevelDB
// namespace description without performing filesystem operations.
package storageleveldbbootstrapplan

import (
	storageleveldbcurrentpointer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-pointer"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
)

const (
	// CurrentName is the standard LevelDB CURRENT basename.
	CurrentName = "CURRENT"
	// ManifestName is the first descriptor file basename.
	ManifestName = "MANIFEST-000001"
	// WALName is the initial reusable write-ahead log basename.
	WALName = "000002.log"
)

// Plan describes the three initial database files. It is not a filesystem
// operation and does not imply that any entry has been created or synced.
type Plan struct {
	CurrentName  string
	Current      []byte
	ManifestName string
	Manifest     []byte
	WALName      string
	WAL          []byte
}

// Compose builds a bytewise-comparator LevelDB 1.23 bootstrap description for
// an empty database with log 2, next file number 3, and last sequence 0.
// maxManifestRecordBytes and maxFieldBytes bound the delegated VersionEdit
// encoding. A lower error is returned unchanged and a refused Plan is zero.
func Compose(maxManifestRecordBytes int, maxFieldBytes uint32) (Plan, error) {
	edit := storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("leveldb.BytewiseComparator")},
		LogNumber:      storageleveldbversionedit.OptionalNumber{Present: true, Value: 2},
		NextFileNumber: storageleveldbversionedit.OptionalNumber{Present: true, Value: 3},
		LastSequence:   storageleveldbversionedit.OptionalNumber{Present: true, Value: 0},
	}
	payload, err := storageleveldbversionedit.Encode(edit, maxManifestRecordBytes, maxFieldBytes)
	if err != nil {
		return Plan{}, err
	}
	manifest, err := storageleveldblogfragment.Encode(0, storageleveldblogfragment.Full, payload)
	if err != nil {
		return Plan{}, err
	}
	current, err := storageleveldbcurrentpointer.Encode(1)
	if err != nil {
		return Plan{}, err
	}
	return Plan{
		CurrentName:  CurrentName,
		Current:      current,
		ManifestName: ManifestName,
		Manifest:     manifest,
		WALName:      WALName,
		WAL:          []byte{},
	}, nil
}
