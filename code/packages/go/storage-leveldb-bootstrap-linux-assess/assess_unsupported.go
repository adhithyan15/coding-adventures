//go:build !linux

package storageleveldbbootstraplinuxassess

import (
	"os"

	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
)

// AssessRoot fails closed on platforms without the supported Linux held-dir
// implementation, before inspecting or changing namespace data.
func AssessRoot(root *os.Root, _ int, _ uint32) (Assessment, error) {
	_, err := storageleveldbdirectorylock.Acquire(root)
	return Assessment{}, err
}
