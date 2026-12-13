//go:build !linux

package storageleveldbbootstraplinuxdirectory

import (
	"io/fs"
	"os"

	storageleveldbbootstrappublish "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-publish"
)

// Open fails closed without touching root on unsupported platforms.
func Open(root *os.Root) (*Adapter, error) {
	if root == nil {
		return nil, ErrNilRoot
	}
	return nil, ErrUnsupported
}

func (*Adapter) Lstat(string) (fs.FileInfo, error)                   { return nil, ErrUnsupported }
func (*Adapter) OpenExisting(string) (*os.File, error)               { return nil, ErrUnsupported }
func (*Adapter) OpenExclusive(string, fs.FileMode) (*os.File, error) { return nil, ErrUnsupported }
func (*Adapter) CreateExclusive(string, fs.FileMode) (storageleveldbbootstrappublish.File, error) {
	return nil, ErrUnsupported
}
func (*Adapter) PublishNoReplace(string, string) error { return ErrUnsupported }
func (*Adapter) Sync() error                           { return ErrUnsupported }
func (*Adapter) Close() error                          { return nil }
