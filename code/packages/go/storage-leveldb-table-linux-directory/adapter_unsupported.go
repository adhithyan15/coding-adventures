//go:build !linux

package storageleveldbtablelinuxdirectory

import (
	"os"

	storageleveldbdurabletablewrite "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-durable-table-write"
)

// Open fails closed without operating on the borrowed root on unsupported systems.
func Open(root *os.Root) (*Adapter, error) {
	if root == nil {
		return nil, ErrNilRoot
	}
	return nil, ErrUnsupported
}

func (*Adapter) CreateExclusive(string) (storageleveldbdurabletablewrite.File, error) {
	return nil, ErrUnsupported
}
func (*Adapter) Sync() error  { return ErrUnsupported }
func (*Adapter) Close() error { return nil }
