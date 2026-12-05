//go:build !linux

// Package storageleveldbbootstraplinuxretry applies one checked bootstrap
// retry on Linux and fails closed on unsupported platforms.
package storageleveldbbootstraplinuxretry

import (
	"os"

	storageleveldbbootstrapretryexecute "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-retry-execute"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
)

// ErrNilRoot is the directory lock package's sentinel for a missing root.
var ErrNilRoot = storageleveldbdirectorylock.ErrNilRoot

// ApplyRoot fails closed on platforms without the Linux directory lease and
// held-directory adapter. It does not inspect root, even if root is closed.
func ApplyRoot(root *os.Root, _ int, _ uint32) (storageleveldbbootstrapretryexecute.Receipt, error) {
	if root == nil {
		return storageleveldbbootstrapretryexecute.Receipt{}, ErrNilRoot
	}
	return storageleveldbbootstrapretryexecute.Receipt{}, storageleveldbdirectorylock.ErrUnsupported
}
