// Package storageleveldbcurrentrecovery owns one CURRENT-selected manifest
// through bounded LevelDB version recovery, then releases only that manifest.
package storageleveldbcurrentrecovery

import (
	"io/fs"

	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	storageleveldbmanifestopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-manifest-open"
)

// Recover selects and opens the manifest named by CURRENT, recovers its
// detached version snapshot, and closes the selected manifest exactly once.
// The caller retains ownership of directory and may reuse it after this call.
// The selected file view must remain stable while replay is in progress.
func Recover(directory fs.FS, comparatorName string, limits storageleveldbheldversionrecovery.Limits) (storageleveldbheldversionrecovery.Recovered, error) {
	manifest, err := storageleveldbmanifestopen.Open(directory)
	if err != nil {
		return storageleveldbheldversionrecovery.Recovered{}, err
	}

	recovered, recoveryErr := storageleveldbheldversionrecovery.Recover(manifest, comparatorName, limits)
	closeErr := manifest.Close()
	if recoveryErr != nil {
		return storageleveldbheldversionrecovery.Recovered{}, recoveryErr
	}
	if closeErr != nil {
		return storageleveldbheldversionrecovery.Recovered{}, closeErr
	}
	return recovered, nil
}
