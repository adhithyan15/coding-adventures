//go:build linux

package storageleveldbreadwrite

import (
	"os"

	storageleveldbbootstraplinuxretry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-linux-retry"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
	storageleveldbwallinuxdirectory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-linux-directory"
)

// RetryLockedRoot resumes one admitted initial bootstrap projection, then
// opens the writable database under the same retained LevelDB LOCK session.
// root is borrowed only while cloning its directory identity. The returned DB
// owns the assessment session and releases it after closing its WAL and table
// readers. Bootstrap and recovery receipts are retained on later failures.
// The caller must provide exclusive namespace ownership against noncooperating
// writers; the kernel lease excludes cooperating LevelDB owners.
func RetryLockedRoot(root *os.Root, limits storageleveldbdirectoryrecovery.Limits) (DB, RetryReceipt, error) {
	if root == nil {
		return DB{}, RetryReceipt{}, storageleveldbdirectorylock.ErrNilRoot
	}
	owned, err := root.OpenRoot(".")
	if err != nil {
		return DB{}, RetryReceipt{}, err
	}
	bootstrapReceipt, session, err := storageleveldbbootstraplinuxretry.ApplyRootWithSession(owned, limits.Manifest.MaxRecordBytes, limits.Manifest.MaxFieldBytes)
	receipt := RetryReceipt{Bootstrap: bootstrapReceipt}
	if err != nil {
		_ = owned.Close()
		return DB{}, receipt, err
	}
	rotationDir, rotationErr := storageleveldbwallinuxdirectory.Open(owned)
	db, recoveryReceipt, openErr := OpenRoot(owned, limits)
	receipt.Recovery = recoveryReceipt
	if openErr != nil {
		if rotationDir != nil {
			_ = rotationDir.Close()
		}
		_ = owned.Close()
		_ = session.Close()
		return DB{}, receipt, openErr
	}
	db.state.directoryLease = session
	db.state.rotationDir = rotationDir
	db.state.rotationErr = rotationErr
	if retainedRoot, rootErr := owned.OpenRoot("."); rootErr != nil {
		db.state.flushUnavailable = rootErr
	} else {
		db.state.flushRoot = retainedRoot
	}
	if closeErr := owned.Close(); closeErr != nil {
		_ = db.Close()
		return DB{}, receipt, closeErr
	}
	return db, receipt, nil
}
