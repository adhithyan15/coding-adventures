// Package storagelsmversionedmemtable provides a single-owner in-memory table
// of versioned values and deletion markers.
package storagelsmversionedmemtable

import (
	"bytes"
	"errors"
	"fmt"

	"github.com/adhithyan15/coding-adventures/code/packages/go/skip-list"
	internalkey "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-internal-key"
)

var ErrNilMemtable = errors.New("versioned memtable: write through nil receiver")

// ReadKind distinguishes a missing key, a value, and a deletion marker.
type ReadKind uint8

const (
	ReadMissing ReadKind = iota
	ReadValue
	ReadDeleted
)

// ReadResult describes the newest version visible at a snapshot. Value bytes
// are detached for ReadValue. Missing and deleted results carry no value.
type ReadResult struct {
	Kind     ReadKind
	Sequence uint64
	Value    []byte
}

type record struct {
	internalKey []byte
	value       []byte
}

// Entry is one immutable run record returned by FrozenRun.EntryAt. Both byte
// slices are detached from the run.
type Entry struct {
	InternalKey []byte
	Value       []byte
}

// FrozenRun is an immutable ordered view captured from one memtable. Its
// internal record bytes are privately owned by the source records that existed
// at freeze time. Indexed reads clone those bytes before returning them.
type FrozenRun struct {
	entries []record
}

// Memtable is a mutable owner of encoded versions. Callers must serialize all
// writes and reads that overlap a write. Inputs are copied before storage, and
// values returned by Get are copied before they leave the table. Its zero value
// is ready for use. Copying a table after its first write shares the underlying
// index and therefore the mutations; use a pointer instead of copying it.
type Memtable struct {
	entries *skiplist.SkipList[record]
}

// New creates an empty versioned memtable.
func New() *Memtable {
	return &Memtable{entries: newEntryIndex()}
}

func newEntryIndex() *skiplist.SkipList[record] {
	less := func(left, right record) bool {
		order, err := internalkey.Compare(left.internalKey, right.internalKey)
		if err != nil {
			// Every record is created by this package after successful encoding.
			// An invalid stored key would therefore mean an internal invariant broke.
			panic(fmt.Sprintf("memtable invariant: stored internal key is invalid: %v", err))
		}
		return order < 0
	}
	return skiplist.New(less)
}

// Put stores or replaces a value at (userKey, sequence). The value and key
// become owned by the memtable. Comparator-equal internal keys replace their
// existing payload without adding another record.
func (m *Memtable) Put(userKey, value []byte, sequence uint64) error {
	encoded, err := internalkey.Encode(userKey, sequence, internalkey.KindValue)
	if err != nil {
		return err
	}
	if m == nil {
		return ErrNilMemtable
	}
	if m.entries == nil {
		m.entries = newEntryIndex()
	}
	m.entries.Insert(record{internalKey: encoded, value: bytes.Clone(value)})
	return nil
}

// Delete stores a deletion marker at (userKey, sequence). It shadows older
// values when a snapshot selects it. It does not physically remove old versions.
func (m *Memtable) Delete(userKey []byte, sequence uint64) error {
	encoded, err := internalkey.Encode(userKey, sequence, internalkey.KindDeletion)
	if err != nil {
		return err
	}
	if m == nil {
		return ErrNilMemtable
	}
	if m.entries == nil {
		m.entries = newEntryIndex()
	}
	m.entries.Insert(record{internalKey: encoded})
	return nil
}

// Mutation is one value or deletion to install in a batch. Delete ignores
// Value, matching the individual Delete method.
type Mutation struct {
	UserKey  []byte
	Value    []byte
	Sequence uint64
	Kind     internalkey.Kind
}

// PreparedBatch contains detached, validated records ready for installation.
// Its records are private and immutable, so copying a PreparedBatch is safe.
// The zero value is an empty prepared batch.
type PreparedBatch struct {
	entries []record
}

// PrepareBatch validates and detaches every mutation without changing a
// memtable. Caller buffers must remain stable until this synchronous call
// returns. It validates all internal keys before cloning any value, preserving
// ApplyBatch's refusal and allocation order. Records retain input order so
// duplicate internal keys resolve in the same order as repeated Put or Delete
// calls.
func PrepareBatch(mutations []Mutation) (PreparedBatch, error) {
	if len(mutations) == 0 {
		return PreparedBatch{}, nil
	}

	prepared := make([]record, 0, len(mutations))
	for _, mutation := range mutations {
		encoded, err := internalkey.Encode(mutation.UserKey, mutation.Sequence, mutation.Kind)
		if err != nil {
			return PreparedBatch{}, err
		}
		prepared = append(prepared, record{internalKey: encoded, value: mutation.Value})
	}
	for index := range prepared {
		if mutations[index].Kind == internalkey.KindValue {
			prepared[index].value = bytes.Clone(prepared[index].value)
		} else {
			prepared[index].value = nil
		}
	}
	return PreparedBatch{entries: prepared}, nil
}

// InstallPrepared installs already validated records into the serialized
// owner. It performs no key or value admission. Prepared records are immutable
// and may therefore be shared across independent memtables.
func (m *Memtable) InstallPrepared(prepared PreparedBatch) error {
	if m == nil {
		return ErrNilMemtable
	}
	if len(prepared.entries) == 0 {
		return nil
	}
	if m.entries == nil {
		m.entries = newEntryIndex()
	}
	for _, entry := range prepared.entries {
		m.entries.Insert(entry)
	}
	return nil
}

// ApplyBatch preflights every mutation before publishing any of them. Inputs
// are detached before the whole batch is installed. Callers serialize this
// operation with all other reads and writes on the table.
func (m *Memtable) ApplyBatch(mutations []Mutation) error {
	if m == nil {
		return ErrNilMemtable
	}
	if len(mutations) == 0 {
		return nil
	}
	prepared, err := PrepareBatch(mutations)
	if err != nil {
		return err
	}
	return m.InstallPrepared(prepared)
}

// Get returns the newest version of userKey visible at snapshotSequence. It
// seeks using a value-kind probe, the highest kind for the requested sequence,
// then rejects the lower-bound result if it belongs to the next user key.
func (m *Memtable) Get(userKey []byte, snapshotSequence uint64) (ReadResult, error) {
	probe, err := internalkey.Encode(userKey, snapshotSequence, internalkey.KindValue)
	if err != nil {
		return ReadResult{}, err
	}
	if m == nil || m.entries == nil {
		return ReadResult{Kind: ReadMissing}, nil
	}
	entry, found := m.entries.FirstGreaterOrEqual(record{internalKey: probe})
	if !found {
		return ReadResult{Kind: ReadMissing}, nil
	}
	return resolveRecord(userKey, entry)
}

// Get returns the newest record for userKey that is visible at
// snapshotSequence. It searches the immutable canonical internal-key order
// directly, so lookup comparisons grow logarithmically with run length. The
// compared keys are borrowed and the returned value is detached. A zero-value
// run behaves as an empty run.
func (run FrozenRun) Get(userKey []byte, snapshotSequence uint64) (ReadResult, error) {
	probe, err := internalkey.Encode(userKey, snapshotSequence, internalkey.KindValue)
	if err != nil {
		return ReadResult{}, err
	}
	low, high := 0, len(run.entries)
	for low < high {
		middle := low + (high-low)/2
		order, err := internalkey.Compare(probe, run.entries[middle].internalKey)
		if err != nil {
			// Frozen records were admitted by this package. An invalid stored key
			// means the private ordered-run invariant has been violated.
			panic(fmt.Sprintf("memtable invariant: frozen internal key is invalid: %v", err))
		}
		if order <= 0 {
			high = middle
		} else {
			low = middle + 1
		}
	}
	if low == len(run.entries) {
		return ReadResult{Kind: ReadMissing}, nil
	}
	return resolveRecord(userKey, run.entries[low])
}

func resolveRecord(userKey []byte, entry record) (ReadResult, error) {
	decoded, err := internalkey.Decode(entry.internalKey)
	if err != nil {
		return ReadResult{}, err
	}
	if !bytes.Equal(decoded.UserKey, userKey) {
		return ReadResult{Kind: ReadMissing}, nil
	}
	if decoded.Kind == internalkey.KindDeletion {
		return ReadResult{Kind: ReadDeleted, Sequence: decoded.Sequence}, nil
	}
	return ReadResult{
		Kind:     ReadValue,
		Sequence: decoded.Sequence,
		Value:    bytes.Clone(entry.value),
	}, nil
}

// Len returns the number of distinct internal keys stored in the table.
func (m *Memtable) Len() int {
	if m == nil || m.entries == nil {
		return 0
	}
	return m.entries.Len()
}

// Freeze captures the current canonical internal-key order. The source table
// must have one mutable owner while this method runs. The returned run remains
// stable if the source is edited afterward. Nil and zero-value sources produce
// a usable empty run.
func (m *Memtable) Freeze() FrozenRun {
	if m == nil || m.entries == nil {
		return FrozenRun{}
	}
	return FrozenRun{entries: m.entries.ToSlice()}
}

// Len returns the number of records captured by the run.
func (run FrozenRun) Len() int {
	return len(run.entries)
}

// EntryAt returns an indexed record with detached internal-key and value
// bytes. An invalid index returns a zero entry and false.
func (run FrozenRun) EntryAt(index int) (Entry, bool) {
	if index < 0 || index >= len(run.entries) {
		return Entry{}, false
	}
	entry := run.entries[index]
	return Entry{
		InternalKey: bytes.Clone(entry.internalKey),
		Value:       bytes.Clone(entry.value),
	}, true
}
