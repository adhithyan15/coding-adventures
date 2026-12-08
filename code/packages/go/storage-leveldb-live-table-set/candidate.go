package storageleveldblivetableset

import (
	"io/fs"
	"sync"

	storageleveldblivepoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-live-table-point"
	storageleveldbtablecatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-catalog"
)

type candidateDisposition uint8

const (
	candidatePending candidateDisposition = iota
	candidateInstalled
	candidateAborted
)

type candidateState struct {
	mu          sync.Mutex
	owner       *setState
	disposition candidateDisposition
	binding     storageleveldbtablecatalog.Table
	table       storageleveldblivepoint.Table
	abortOnce   sync.Once
	abortErr    error
}

// Candidate owns a fully verified table that has not yet become visible to
// Set lookups. Copies share one install-or-abort disposition. Prepare creates
// candidates; Install transfers ownership to the originating Set, while
// Abort closes an uninstalled candidate exactly once.
type Candidate struct {
	state *candidateState
}

// Prepare opens and fully verifies one table without exposing it to lookups.
// The directory is borrowed only for this call. Existing closed, zero-number,
// and duplicate refusals happen before filesystem work. The set is checked
// again after admission I/O so candidates made stale by Close or another
// addition are closed before Prepare returns.
func (set Set) Prepare(directory fs.FS, binding storageleveldbtablecatalog.Table) (Candidate, error) {
	if set.state == nil {
		return Candidate{}, fs.ErrClosed
	}
	owner := set.state
	owner.mu.RLock()
	if owner.closed {
		owner.mu.RUnlock()
		return Candidate{}, fs.ErrClosed
	}
	if binding.Number == 0 {
		owner.mu.RUnlock()
		return Candidate{}, ErrInvalidBindingOrder
	}
	if _, exists := owner.byNumber[binding.Number]; exists {
		owner.mu.RUnlock()
		return Candidate{}, ErrDuplicateFileNumber
	}
	owner.mu.RUnlock()

	table, err := storageleveldblivepoint.Open(directory, binding)
	if err != nil {
		return Candidate{}, err
	}
	candidate := Candidate{state: &candidateState{owner: owner, binding: binding, table: table}}

	owner.mu.RLock()
	if owner.closed {
		owner.mu.RUnlock()
		_ = candidate.Abort()
		return Candidate{}, fs.ErrClosed
	}
	if _, exists := owner.byNumber[binding.Number]; exists {
		owner.mu.RUnlock()
		_ = candidate.Abort()
		return Candidate{}, ErrDuplicateFileNumber
	}
	owner.mu.RUnlock()
	return candidate, nil
}

// Install atomically adopts a prepared candidate into its originating Set.
// It performs only in-memory checks and state changes; it does no file I/O.
// On refusal a still-pending candidate remains caller-owned, so the caller
// must Abort it after leaving any publication lock. A candidate for another
// Set is refused without consuming or changing that candidate.
func (set Set) Install(candidate Candidate) error {
	if set.state == nil {
		return fs.ErrClosed
	}
	if candidate.state == nil {
		return ErrInvalidCandidate
	}
	if candidate.state.owner != set.state {
		return ErrCandidateOwner
	}

	prepared := candidate.state
	prepared.mu.Lock()
	defer prepared.mu.Unlock()
	if prepared.disposition != candidatePending {
		return ErrCandidateConsumed
	}
	owner := set.state
	owner.mu.Lock()
	defer owner.mu.Unlock()
	if owner.closed {
		return fs.ErrClosed
	}
	if _, exists := owner.byNumber[prepared.binding.Number]; exists {
		return ErrDuplicateFileNumber
	}
	index := len(owner.ordered)
	owner.ordered = append(owner.ordered, heldTable{binding: prepared.binding, table: prepared.table})
	owner.byNumber[prepared.binding.Number] = index
	prepared.table = storageleveldblivepoint.Table{}
	prepared.disposition = candidateInstalled
	return nil
}

// Abort closes an uninstalled candidate exactly once. Repeated calls return
// the same first close error. Calling Abort after Install is a no-op because
// Set owns the table; calling it on a zero Candidate also succeeds.
func (candidate Candidate) Abort() error {
	if candidate.state == nil {
		return nil
	}
	prepared := candidate.state
	prepared.abortOnce.Do(func() {
		prepared.mu.Lock()
		if prepared.disposition != candidatePending {
			prepared.mu.Unlock()
			return
		}
		prepared.disposition = candidateAborted
		table := prepared.table
		prepared.table = storageleveldblivepoint.Table{}
		prepared.mu.Unlock()
		prepared.abortErr = table.Close()
	})
	return prepared.abortErr
}
