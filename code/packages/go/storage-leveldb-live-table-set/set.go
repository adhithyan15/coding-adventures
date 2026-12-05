// Package storageleveldblivetableset owns an ordered set of verified live
// LevelDB tables and exposes the manifest-version point callback.
package storageleveldblivetableset

import (
	"errors"
	"io/fs"
	"sync"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldblivepoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-live-table-point"
	storageleveldbtablecatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-catalog"
	storageleveldbtablepoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
)

var (
	ErrInvalidBindingOrder  = errors.New("LevelDB live table set: bindings must have positive strictly increasing numbers")
	ErrUnknownFileNumber    = errors.New("LevelDB live table set: unknown file number")
	ErrDuplicateFileNumber  = errors.New("LevelDB live table set: duplicate file number")
	ErrDeclaredSizeMismatch = errors.New("LevelDB live table set: lookup extent differs from admitted extent")
)

type heldTable struct {
	binding storageleveldbtablecatalog.Table
	table   storageleveldblivepoint.Table
}

type setState struct {
	mu        sync.RWMutex
	closed    bool
	closeOnce sync.Once
	closeErr  error
	ordered   []heldTable
	byNumber  map[uint64]int
}

// Set owns every table admitted from its ordered catalog. Copies share table
// readers, lookup admission, and one memoized Close result.
type Set struct {
	state *setState
}

// Open eagerly opens and verifies every binding in positive strictly
// increasing file-number order. It copies the binding identities and borrows
// directory only for admission. If admission fails or panics, already opened
// tables close in reverse order and the original admission failure is kept.
// An empty catalog returns a valid open set without touching directory.
func Open(directory fs.FS, bindings []storageleveldbtablecatalog.Table) (Set, error) {
	for index, binding := range bindings {
		if binding.Number == 0 || (index > 0 && binding.Number <= bindings[index-1].Number) {
			return Set{}, ErrInvalidBindingOrder
		}
	}

	ordered := make([]heldTable, 0, len(bindings))
	complete := false
	defer func() {
		if !complete {
			_ = closeReverse(ordered)
		}
	}()

	for _, binding := range bindings {
		table, err := storageleveldblivepoint.Open(directory, binding)
		if err != nil {
			return Set{}, err
		}
		ordered = append(ordered, heldTable{binding: binding, table: table})
	}

	byNumber := make(map[uint64]int, len(ordered))
	for index, entry := range ordered {
		byNumber[entry.binding.Number] = index
	}
	set := Set{state: &setState{ordered: ordered, byNumber: byNumber}}
	complete = true
	return set, nil
}

// Add verifies and adopts one additional table. A positive file number must
// not already be present. Admission I/O happens without the set lock, so
// lookups of existing tables continue; the set is rechecked before adoption
// to serialize concurrent additions and Close. If Close or a duplicate wins
// during admission, the newly opened candidate is closed exactly once and
// the primary refusal is returned.
func (set Set) Add(directory fs.FS, binding storageleveldbtablecatalog.Table) error {
	if set.state == nil {
		return fs.ErrClosed
	}
	state := set.state
	state.mu.RLock()
	if state.closed {
		state.mu.RUnlock()
		return fs.ErrClosed
	}
	if binding.Number == 0 {
		state.mu.RUnlock()
		return ErrInvalidBindingOrder
	}
	if _, exists := state.byNumber[binding.Number]; exists {
		state.mu.RUnlock()
		return ErrDuplicateFileNumber
	}
	state.mu.RUnlock()

	table, err := storageleveldblivepoint.Open(directory, binding)
	if err != nil {
		return err
	}

	state.mu.Lock()
	if state.closed {
		state.mu.Unlock()
		_ = table.Close()
		return fs.ErrClosed
	}
	if _, exists := state.byNumber[binding.Number]; exists {
		state.mu.Unlock()
		_ = table.Close()
		return ErrDuplicateFileNumber
	}
	index := len(state.ordered)
	state.ordered = append(state.ordered, heldTable{binding: binding, table: table})
	state.byNumber[binding.Number] = index
	state.mu.Unlock()
	return nil
}

// Lookup implements the manifest-version table callback. Unknown numbers and
// mismatched declared extents refuse before reading a data block. Calls hold
// admission through the complete point query, so Close waits for every
// in-flight read and prevents subsequent ones.
func (set Set) Lookup(file storageleveldbfilerange.Metadata, user []byte, snapshot uint64) (storageleveldbtablepoint.Result, error) {
	if set.state == nil {
		return storageleveldbtablepoint.Result{}, fs.ErrClosed
	}
	state := set.state
	state.mu.RLock()
	defer state.mu.RUnlock()
	if state.closed {
		return storageleveldbtablepoint.Result{}, fs.ErrClosed
	}
	index, exists := state.byNumber[file.Number]
	if !exists {
		return storageleveldbtablepoint.Result{}, ErrUnknownFileNumber
	}
	entry := state.ordered[index]
	if file.FileSize != entry.binding.DeclaredSize {
		return storageleveldbtablepoint.Result{}, ErrDeclaredSizeMismatch
	}
	return entry.table.Lookup(user, snapshot)
}

// Close excludes new lookups, waits for admitted ones, and closes every held
// table in reverse admission order. It continues after a close error and all
// Set copies return the same first reverse-order Close error. A zero Set
// closes successfully.
func (set Set) Close() error {
	if set.state == nil {
		return nil
	}
	state := set.state
	state.closeOnce.Do(func() {
		state.mu.Lock()
		state.closed = true
		state.mu.Unlock()
		state.closeErr = closeReverse(state.ordered)
	})
	return state.closeErr
}

func closeReverse(ordered []heldTable) error {
	var first error
	for index := len(ordered) - 1; index >= 0; index-- {
		if err := ordered[index].table.Close(); err != nil && first == nil {
			first = err
		}
	}
	return first
}
