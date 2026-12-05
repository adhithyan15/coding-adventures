// Package storageleveldbbootstraplinuxassess reads one bounded bootstrap
// snapshot under a Linux LevelDB directory lease.
package storageleveldbbootstraplinuxassess

import (
	"errors"
	"os"
	"sync"

	storageleveldbbootstrapassess "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-assess"
	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
)

// Assessment is the pure classifier's detached projection result.
type Assessment = storageleveldbbootstrapassess.Assessment

// ErrEntryChanged reports that a basename referred to a different inode
// between no-follow qualification and the opened descriptor's fstat.
var ErrEntryChanged = errors.New("LevelDB bootstrap assess: entry identity changed")

// ErrUnrecognized reports that a session capture cannot safely be supplied to
// the pure bootstrap assessor or retry planner.
var ErrUnrecognized = errors.New("LevelDB bootstrap assess: unrecognized namespace")

// ErrSessionClosed reports Snapshot after Close.
var ErrSessionClosed = errors.New("LevelDB bootstrap assess: session closed")

// Session is a copy-safe handle to one shared lifecycle state. Copies share
// the same lease, roots, lock, and close operation.
type Session struct{ state *sessionState }

type sessionState struct {
	mu                     sync.Mutex
	closed                 bool
	closeErr               error
	ownedRoot              *os.Root
	directory              *os.File
	lease                  storageleveldbdirectorylock.Lease
	plan                   storageleveldbbootstrapplan.Plan
	maxManifestRecordBytes int
	maxFieldBytes          uint32
}

// Close serializes with Snapshot, closes the directory before its root, then
// releases the lease last. Every close is attempted and the first error is
// memoized across calls.
func (session *Session) Close() error {
	if session == nil || session.state == nil {
		return nil
	}
	state := session.state
	state.mu.Lock()
	defer state.mu.Unlock()
	if state.closed {
		return state.closeErr
	}
	state.closed = true
	if state.directory != nil {
		if err := state.directory.Close(); err != nil {
			state.closeErr = err
		}
	}
	if state.ownedRoot != nil {
		if err := state.ownedRoot.Close(); state.closeErr == nil {
			state.closeErr = err
		}
	}
	if err := state.lease.Close(); state.closeErr == nil {
		state.closeErr = err
	}
	return state.closeErr
}
