// Package storagelsmentrysourcemerge merges bounded pull-based streams of
// canonical LevelDB internal-key entries without collecting their union.
package storagelsmentrysourcemerge

import (
	"bytes"
	"errors"
	"reflect"

	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
	memtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

var (
	// ErrInvalidLimits reports a fan-in limit below one.
	ErrInvalidLimits = errors.New("LSM source merge: invalid limits")
	// ErrSourceLimit reports more sources than the configured fan-in.
	ErrSourceLimit = errors.New("LSM source merge: source count exceeds fan-in")
	// ErrNilSource reports a nil or typed-nil source slot.
	ErrNilSource = errors.New("LSM source merge: nil source")
	// ErrRetainedHeadBytes reports that admitting a head exceeds the byte budget.
	ErrRetainedHeadBytes = errors.New("LSM source merge: retained head byte limit exceeded")
	// ErrSourceOrder reports a duplicate or descending key within one source.
	ErrSourceOrder = errors.New("LSM source merge: source keys are not strictly increasing")
	// ErrNilCursor reports a Next call on a nil cursor.
	ErrNilCursor = errors.New("LSM source merge: nil cursor")
)

// EntrySource yields entries in strictly increasing canonical internal-key
// order. A returned entry's byte slices may be borrowed until the next call;
// the cursor copies bytes it retains. The caller owns the source lifetime and
// is responsible for closing it. Returning ok=false and err=nil means
// permanent EOF; a temporary pause needs a separate source-level signal.
type EntrySource interface {
	Next() (memtable.Entry, bool, error)
}

// Limits bound the number of simultaneous sources and the total bytes in
// cursor-owned current heads. A fan-in of one is useful for adapting a single
// source. MaxRetainedHeadBytes may be zero, in which case no nonempty entry
// head can be admitted.
type Limits struct {
	MaxFanIn             int
	MaxRetainedHeadBytes uint64
}

type sourceState struct {
	source EntrySource
	head   memtable.Entry
	bytes  uint64
	has    bool
}

// Cursor is a single-owner merge cursor. Its zero value is usable as an empty
// cursor. It retains at most one detached entry per source and is not safe for
// concurrent Next calls.
type Cursor struct {
	sources   []sourceState
	maxHead   uint64
	headBytes uint64
	terminal  error
	done      bool
}

// NewCursor validates all limits and source slots before making any source
// calls, then primes at most one head per source in source order. If priming
// fails, the exact first source or validation error is returned and no cursor
// is returned; already consumed source prefixes remain caller-owned. It never
// closes sources.
func NewCursor(sources []EntrySource, limits Limits) (*Cursor, error) {
	if limits.MaxFanIn < 1 {
		return nil, ErrInvalidLimits
	}
	if len(sources) > limits.MaxFanIn {
		return nil, ErrSourceLimit
	}
	for _, source := range sources {
		if absentSource(source) {
			return nil, ErrNilSource
		}
	}

	cursor := &Cursor{
		sources: make([]sourceState, len(sources)),
		maxHead: limits.MaxRetainedHeadBytes,
		done:    len(sources) == 0,
	}
	for index, source := range sources {
		cursor.sources[index].source = source
		entry, ok, err := source.Next()
		if err != nil {
			return nil, err
		}
		if !ok {
			cursor.sources[index].source = nil
			continue
		}
		if err := validateKey(entry.InternalKey); err != nil {
			return nil, err
		}
		entryBytes := byteSize(entry)
		if entryBytes > cursor.maxHead-cursor.headBytes {
			return nil, ErrRetainedHeadBytes
		}
		state := &cursor.sources[index]
		state.head = cloneEntry(entry)
		state.bytes = entryBytes
		state.has = true
		cursor.headBytes += entryBytes
	}
	if cursor.headBytes == 0 {
		cursor.finishIfEmpty()
	}
	return cursor, nil
}

// Next returns the smallest current key. Exact internal-key ties choose the
// earliest source and advance every tied source, removing duplicate records
// while retaining distinct versions and tombstones. A tie cohort is emitted
// only after all of its sources advance successfully. Thus a source failure
// preserves the already emitted prefix and does not emit a partial cohort.
// The first source, key, ordering, or byte-limit error becomes terminal and is
// returned unchanged by later calls without reading more sources. Returned
// entries are detached. Peak cursor-owned data is at most MaxRetainedHeadBytes
// plus one detached output entry while a tie cohort advances. The budget
// counts live key/value payload lengths only; source buffers and allocator
// slack are outside that accounting.
func (cursor *Cursor) Next() (memtable.Entry, bool, error) {
	if cursor == nil {
		return memtable.Entry{}, false, ErrNilCursor
	}
	if cursor.terminal != nil {
		return memtable.Entry{}, false, cursor.terminal
	}
	if cursor.done {
		return memtable.Entry{}, false, nil
	}

	best := -1
	for index := range cursor.sources {
		state := &cursor.sources[index]
		if !state.has {
			continue
		}
		if best == -1 {
			best = index
			continue
		}
		order, err := internalkey.Compare(state.head.InternalKey, cursor.sources[best].head.InternalKey)
		if err != nil {
			return memtable.Entry{}, false, cursor.fail(err)
		}
		if order < 0 {
			best = index
		}
	}
	if best == -1 {
		cursor.finishIfEmpty()
		return memtable.Entry{}, false, nil
	}

	winner := cloneEntry(cursor.sources[best].head)
	winnerKey := winner.InternalKey
	for index := range cursor.sources {
		state := &cursor.sources[index]
		if !state.has {
			continue
		}
		order, err := internalkey.Compare(state.head.InternalKey, winnerKey)
		if err != nil {
			return memtable.Entry{}, false, cursor.fail(err)
		}
		if order == 0 {
			if err := cursor.advance(index); err != nil {
				return memtable.Entry{}, false, cursor.fail(err)
			}
		}
	}
	cursor.finishIfEmpty()
	return winner, true, nil
}

func (cursor *Cursor) advance(index int) error {
	state := &cursor.sources[index]
	previous := state.head.InternalKey
	entry, ok, err := state.source.Next()
	if err != nil {
		return err
	}
	if !ok {
		cursor.headBytes -= state.bytes
		*state = sourceState{}
		return nil
	}
	order, err := internalkey.Compare(previous, entry.InternalKey)
	if err != nil {
		return err
	}
	if order >= 0 {
		return ErrSourceOrder
	}
	retainedWithoutOld := cursor.headBytes - state.bytes
	entryBytes := byteSize(entry)
	if entryBytes > cursor.maxHead-retainedWithoutOld {
		return ErrRetainedHeadBytes
	}
	state.head = memtable.Entry{}
	state.bytes = 0
	state.has = false
	cursor.headBytes = retainedWithoutOld
	state.head = cloneEntry(entry)
	state.bytes = entryBytes
	state.has = true
	cursor.headBytes = retainedWithoutOld + entryBytes
	return nil
}

func (cursor *Cursor) fail(err error) error {
	cursor.terminal = err
	for index := range cursor.sources {
		cursor.sources[index] = sourceState{}
	}
	cursor.sources = nil
	cursor.headBytes = 0
	return err
}

func (cursor *Cursor) finishIfEmpty() {
	for index := range cursor.sources {
		if cursor.sources[index].has {
			return
		}
	}
	cursor.done = true
	cursor.sources = nil
	cursor.headBytes = 0
}

func validateKey(key []byte) error {
	_, err := internalkey.Compare(key, key)
	return err
}

func byteSize(entry memtable.Entry) uint64 {
	return uint64(len(entry.InternalKey)) + uint64(len(entry.Value))
}

func cloneEntry(entry memtable.Entry) memtable.Entry {
	return memtable.Entry{InternalKey: bytes.Clone(entry.InternalKey), Value: bytes.Clone(entry.Value)}
}

func absentSource(source EntrySource) bool {
	if source == nil {
		return true
	}
	value := reflect.ValueOf(source)
	switch value.Kind() {
	case reflect.Chan, reflect.Func, reflect.Interface, reflect.Map, reflect.Pointer, reflect.Slice:
		return value.IsNil()
	default:
		return false
	}
}
