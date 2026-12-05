// Package storageleveldbbootstraplinuxassess reads one bounded bootstrap
// snapshot under a Linux LevelDB directory lease.
package storageleveldbbootstraplinuxassess

import (
	"errors"

	storageleveldbbootstrapassess "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-assess"
)

// Assessment is the pure classifier's detached projection result.
type Assessment = storageleveldbbootstrapassess.Assessment

// ErrEntryChanged reports that a basename referred to a different inode
// between no-follow qualification and the opened descriptor's fstat.
var ErrEntryChanged = errors.New("LevelDB bootstrap assess: entry identity changed")
