//go:build !linux

package storageleveldbretaineddirectory

import (
	"io/fs"
	"os"
)

// Open fails closed without inspecting a nonnil root on unsupported platforms.
func Open(root *os.Root) (*Directory, error) {
	if root == nil {
		return nil, ErrNilRoot
	}
	return nil, ErrUnsupported
}

func (directory *Directory) CreateExclusive(name string, perm fs.FileMode) (*os.File, error) {
	if !validBasename(name) {
		return nil, ErrInvalidBasename
	}
	return nil, ErrUnsupported
}
func (directory *Directory) UnlinkRegular(name string) error {
	if !validBasename(name) {
		return ErrInvalidBasename
	}
	return ErrUnsupported
}
func (directory *Directory) OpenRegular(name string, mode OpenMode) (*os.File, error) {
	if mode != ReadOnly && mode != ReadWrite {
		return nil, ErrInvalidOpenMode
	}
	if !validBasename(name) {
		return nil, ErrInvalidBasename
	}
	return nil, ErrUnsupported
}
func (*Directory) Sync() error  { return ErrUnsupported }
func (*Directory) Close() error { return nil }
