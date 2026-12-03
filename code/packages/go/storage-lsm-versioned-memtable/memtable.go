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
