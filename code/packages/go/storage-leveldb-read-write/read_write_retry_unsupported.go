//go:build !linux

package storageleveldbreadwrite

import (
	"os"

	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
)

// RetryLockedRoot fails closed without inspecting root on unsupported systems.
func RetryLockedRoot(root *os.Root, _ storageleveldbdirectoryrecovery.Limits) (DB, RetryReceipt, error) {
	if root == nil {
		return DB{}, RetryReceipt{}, storageleveldbdirectorylock.ErrNilRoot
	}
	return DB{}, RetryReceipt{}, storageleveldbdirectorylock.ErrUnsupported
}
