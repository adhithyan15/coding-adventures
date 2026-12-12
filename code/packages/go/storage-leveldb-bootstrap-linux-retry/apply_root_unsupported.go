//go:build !linux

// Package storageleveldbbootstraplinuxretry applies one checked bootstrap
// retry on Linux and fails closed on unsupported platforms.
package storageleveldbbootstraplinuxretry

import (
	"os"

	storageleveldbbootstraplinuxassess "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-linux-assess"
	storageleveldbbootstrapretryexecute "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-retry-execute"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
)

// ErrNilRoot is the directory lock package's sentinel for a missing root.
var ErrNilRoot = storageleveldbdirectorylock.ErrNilRoot

// ApplyRoot fails closed on platforms without the Linux directory lease and
// held-directory adapter. It does not inspect root, even if root is closed.
func ApplyRoot(root *os.Root, _ int, _ uint32) (storageleveldbbootstrapretryexecute.Receipt, error) {
	receipt, session, err := ApplyRootWithSession(root, 0, 0)
	if err != nil {
		return receipt, err
	}
	return receipt, session.Close()
}

// ApplyRootWithSession fails closed without inspecting root and never returns
// a session on unsupported platforms.
func ApplyRootWithSession(root *os.Root, _ int, _ uint32) (storageleveldbbootstrapretryexecute.Receipt, *storageleveldbbootstraplinuxassess.Session, error) {
	if root == nil {
		return storageleveldbbootstrapretryexecute.Receipt{}, nil, ErrNilRoot
	}
	return storageleveldbbootstrapretryexecute.Receipt{}, nil, storageleveldbdirectorylock.ErrUnsupported
}
