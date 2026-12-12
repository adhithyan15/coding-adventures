//go:build !linux

package storageleveldbbootstraplinuxassess

import (
	"os"

	storageleveldbbootstrapassess "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-assess"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
)

// AssessRoot fails closed on platforms without the supported Linux held-dir
// implementation, before inspecting or changing namespace data.
func AssessRoot(root *os.Root, _ int, _ uint32) (Assessment, error) {
	_, err := storageleveldbdirectorylock.Acquire(root)
	return Assessment{}, err
}

// Begin fails closed on platforms without the supported Linux held-dir
// implementation, before inspecting or changing namespace data.
func Begin(root *os.Root, _ int, _ uint32) (*Session, error) {
	lease, err := storageleveldbdirectorylock.Acquire(root)
	if err != nil {
		return nil, err
	}
	_ = lease.Close()
	return nil, storageleveldbdirectorylock.ErrUnsupported
}

// Snapshot is unsupported because no session can be acquired on this platform.
func (*Session) Snapshot() (storageleveldbbootstrapassess.Snapshot, error) {
	return storageleveldbbootstrapassess.Snapshot{}, storageleveldbdirectorylock.ErrUnsupported
}
