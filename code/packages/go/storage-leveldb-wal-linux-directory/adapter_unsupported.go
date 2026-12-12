//go:build !linux

package storageleveldbwallinuxdirectory

import (
	"os"

	storageleveldbwalprepare "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-prepare"
)

// Open fails closed without operating on root on unsupported systems.
func Open(root *os.Root) (*Adapter, error) {
	if root == nil {
		return nil, ErrNilRoot
	}
	return nil, ErrUnsupported
}

func (*Adapter) CreateExclusive(string) (storageleveldbwalprepare.File, error) {
	return nil, ErrUnsupported
}
func (*Adapter) RemoveWAL(string) error         { return ErrUnsupported }
func (*Adapter) RemoveObservedWAL(string) error { return ErrUnsupported }
func (*Adapter) Sync() error                    { return ErrUnsupported }
func (*Adapter) Close() error                   { return nil }
