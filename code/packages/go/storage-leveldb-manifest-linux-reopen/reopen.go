// Package storageleveldbmanifestlinuxreopen selects and repairs a MANIFEST
// through one caller-held Linux retained-directory identity.
package storageleveldbmanifestlinuxreopen

import (
	"os"

	storageleveldbcurrentpointer "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-pointer"
	storageleveldbcurrentread "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-current-read"
	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	storageleveldblogtailrepair "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-tail-repair"
	storageleveldbmanifesttailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-manifest-tail-restore"
	storageleveldbretaineddirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-retained-directory"
	storageleveldbversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-recovery"
)

// Opened is the exact CURRENT selection and checked manifest snapshot held
// with its caller-owned read-write file descriptor.
type Opened struct {
	Pointer  storageleveldbcurrentpointer.Pointer
	Snapshot storageleveldbversionrecovery.Snapshot
	File     *os.File
}

// Open reads CURRENT through the supplied retained directory, opens exactly
// the descriptor basename it selects, and runs checked replay plus tail
// restoration on that same file. The caller must already hold the database
// lease and serialize use of directory and its returned file. Open does not
// acquire or close the directory, change CURRENT, or return the file on error.
func Open(directory *storageleveldbretaineddirectory.Directory, comparatorName string, limits storageleveldbheldversionrecovery.Limits) (Opened, storageleveldblogtailrepair.Receipt, error) {
	current, err := directory.OpenRegular("CURRENT", storageleveldbretaineddirectory.ReadOnly)
	if err != nil {
		return Opened{}, noEffects(), err
	}
	currentInfo, err := current.Stat()
	if err != nil {
		return Opened{}, noEffects(), closeWithFirst(current, err)
	}
	pointer, readErr := storageleveldbcurrentread.Read(current, currentInfo.Size())
	closeErr := current.Close()
	if readErr != nil {
		return Opened{}, noEffects(), readErr
	}
	if closeErr != nil {
		return Opened{}, noEffects(), closeErr
	}

	manifest, err := directory.OpenRegular(pointer.Name, storageleveldbretaineddirectory.ReadWrite)
	if err != nil {
		return Opened{}, noEffects(), err
	}
	manifestInfo, err := manifest.Stat()
	if err != nil {
		return Opened{}, noEffects(), closeWithFirst(manifest, err)
	}
	size := manifestInfo.Size()
	snapshot, receipt, err := storageleveldbmanifesttailrestore.Restore(manifest, size, comparatorName, limits)
	if err != nil {
		return Opened{}, receipt, closeWithFirst(manifest, err)
	}
	return Opened{Pointer: pointer, Snapshot: snapshot, File: manifest}, receipt, nil
}

func closeWithFirst(file *os.File, first error) error {
	_ = file.Close()
	return first
}

func noEffects() storageleveldblogtailrepair.Receipt {
	return storageleveldblogtailrepair.Receipt{Stage: storageleveldblogtailrepair.StageNoEffects}
}
