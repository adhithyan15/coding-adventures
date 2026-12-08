// Package storagelsmmergefrozenruns merges immutable versioned memtable runs
// without materializing their union.
package storagelsmmergefrozenruns

import (
	"errors"
	"fmt"

	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	memtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

const MaxRuns = 64

var ErrTooManyRuns = errors.New("LSM frozen-run merge: more than 64 runs")

// Cursor owns one current head from each nonempty run. It is single-owner.
// Separate cursors may safely read the same immutable runs concurrently.
type Cursor struct {
	runs []runHead
}

type runHead struct {
	run      memtable.FrozenRun
	position int
	entry    memtable.Entry
}

// NewCursor copies the caller's run-handle slice and primes one owned head
// from each nonempty run. Runs must already use canonical internal-key order.
func NewCursor(runs []memtable.FrozenRun) (*Cursor, error) {
	if len(runs) > MaxRuns {
		return nil, ErrTooManyRuns
	}
	cursor := &Cursor{
		runs: make([]runHead, len(runs)),
	}
	for index, run := range runs {
		cursor.runs[index].run = run
		entry, ok := run.EntryAt(0)
		if ok {
			cursor.runs[index].entry = entry
		}
	}
	return cursor, nil
}

// Next returns the next canonical entry. Exact internal-key duplicates are
// resolved in favor of the earliest listed run and all older copies advance.
func (cursor *Cursor) Next() (memtable.Entry, bool) {
	if cursor == nil {
		return memtable.Entry{}, false
	}
	best := -1
	for index := range cursor.runs {
		if cursor.runs[index].entry.InternalKey == nil {
			continue
		}
		if best == -1 || compare(cursor.runs[index].entry.InternalKey, cursor.runs[best].entry.InternalKey) < 0 {
			best = index
		}
	}
	if best == -1 {
		return memtable.Entry{}, false
	}

	result := cursor.runs[best].entry
	selectedKey := result.InternalKey
	for index := range cursor.runs {
		if cursor.runs[index].entry.InternalKey != nil && compare(cursor.runs[index].entry.InternalKey, selectedKey) == 0 {
			cursor.advance(index)
		}
	}
	return result, true
}

func (cursor *Cursor) advance(index int) {
	run := &cursor.runs[index]
	run.position++
	entry, ok := run.run.EntryAt(run.position)
	if !ok {
		run.entry = memtable.Entry{}
		run.run = memtable.FrozenRun{}
		return
	}
	run.entry = entry
}

func compare(left, right []byte) int {
	order, err := internalkey.Compare(left, right)
	if err != nil {
		// FrozenRun entries are created only after successful internal-key
		// encoding. An invalid entry means a package invariant was violated.
		panic(fmt.Sprintf("frozen run invariant: invalid internal key: %v", err))
	}
	return order
}
