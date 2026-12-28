// Package openaddressinghashmap implements a byte-key hash map with linear
// probing, tombstones, and DT17 FNV-1a-32 bucket selection.
package openaddressinghashmap

import (
	"bytes"
	"errors"
	"fmt"
	"sort"

	hashfunctions "github.com/adhithyan15/coding-adventures/code/packages/go/hash-functions"
)

const (
	DefaultSlotCapacity = 16
	MaxSlotCapacity     = 1 << 20
)

var (
	ErrInvalidCapacity = errors.New("invalid open-addressing slot capacity")
	ErrTableFull       = errors.New("open-addressing table is full")
	ErrNilMap          = errors.New("cannot insert into nil open-addressing map")
)

type Entry[V any] struct {
	Key   []byte
	Value V
}

type slotState uint8

const (
	empty slotState = iota
	occupied
	tombstone
)

type slot[V any] struct {
	state slotState
	key   []byte
	value V
}

// OpenAddressingHashMap stores each entry in a slot reached by linear probing.
// It is not safe for concurrent mutation or concurrent read/write without
// external locking. Keys are owned copies; generic values are shallow copies.
type OpenAddressingHashMap[V any] struct {
	slots      []slot[V]
	size       int
	tombstones int
	limit      int
}

// New constructs an empty table with DefaultSlotCapacity slots.
func New[V any]() *OpenAddressingHashMap[V] {
	return &OpenAddressingHashMap[V]{slots: make([]slot[V], DefaultSlotCapacity), limit: MaxSlotCapacity}
}

// NewWithCapacity accepts every initial slot count in 1..MaxSlotCapacity.
func NewWithCapacity[V any](capacity int) (*OpenAddressingHashMap[V], error) {
	return newWithLimit[V](capacity, MaxSlotCapacity)
}

// newWithLimit is an internal seam for bounded full-table tests. Production
// constructors always use MaxSlotCapacity as the growth limit.
func newWithLimit[V any](capacity, limit int) (*OpenAddressingHashMap[V], error) {
	if capacity < 1 || limit < capacity || limit > MaxSlotCapacity {
		return nil, fmt.Errorf("%w: initial=%d limit=%d (want 1 <= initial <= limit <= %d)", ErrInvalidCapacity, capacity, limit, MaxSlotCapacity)
	}
	return &OpenAddressingHashMap[V]{slots: make([]slot[V], capacity), limit: limit}, nil
}

func (m *OpenAddressingHashMap[V]) ensureSlots() {
	if m.limit == 0 {
		m.limit = MaxSlotCapacity
	}
	if len(m.slots) == 0 {
		m.slots = make([]slot[V], DefaultSlotCapacity)
	}
}

func homeSlot(key []byte, capacity int) int {
	return int(hashfunctions.Fnv1a32(key) % uint32(capacity))
}

func nextSlotCapacity(capacity, limit int) int {
	if capacity >= limit {
		return capacity
	}
	if capacity > limit/2 {
		return limit
	}
	return capacity * 2
}

// find scans until an EMPTY slot or one complete table cycle. It returns an
// occupied matching position, or the earliest tombstone/empty insertion slot.
func (m *OpenAddressingHashMap[V]) find(key []byte) (found, insert int) {
	insert = -1
	position := homeSlot(key, len(m.slots))
	for probes := 0; probes < len(m.slots); probes++ {
		current := m.slots[position]
		switch current.state {
		case occupied:
			if bytes.Equal(current.key, key) {
				return position, insert
			}
		case tombstone:
			if insert < 0 {
				insert = position
			}
		case empty:
			if insert < 0 {
				insert = position
			}
			return -1, insert
		}
		position++
		if position == len(m.slots) {
			position = 0
		}
	}
	return -1, insert
}

// rehash moves live entries to a new empty table, discarding tombstones.
// Stored keys remain private; copies are made only for public snapshots/Clone.
func (m *OpenAddressingHashMap[V]) rehash(capacity int) {
	old := m.slots
	m.slots = make([]slot[V], capacity)
	m.tombstones = 0
	for _, entry := range old {
		if entry.state != occupied {
			continue
		}
		position := homeSlot(entry.key, capacity)
		for m.slots[position].state == occupied {
			position++
			if position == capacity {
				position = 0
			}
		}
		m.slots[position] = entry
	}
}

// Set inserts or overwrites a byte key. A distinct insert on a full table
// at its capacity limit returns ErrTableFull without changing the table.
func (m *OpenAddressingHashMap[V]) Set(key []byte, value V) error {
	if m == nil {
		return ErrNilMap
	}
	m.ensureSlots()
	found, insert := m.find(key)
	if found >= 0 {
		m.slots[found].value = value
		return nil
	}
	capacity := len(m.slots)
	if (m.size+1)*4 > capacity*3 && capacity < m.limit {
		m.rehash(nextSlotCapacity(capacity, m.limit))
		_, insert = m.find(key)
	} else if m.tombstones*2 >= capacity {
		m.rehash(capacity)
		_, insert = m.find(key)
	}
	if insert < 0 {
		return ErrTableFull
	}
	if m.slots[insert].state == tombstone {
		m.tombstones--
	}
	m.slots[insert] = slot[V]{state: occupied, key: bytes.Clone(key), value: value}
	m.size++
	return nil
}

func (m *OpenAddressingHashMap[V]) Get(key []byte) (V, bool) {
	if m != nil && len(m.slots) != 0 {
		if found, _ := m.find(key); found >= 0 {
			return m.slots[found].value, true
		}
	}
	var zero V
	return zero, false
}

func (m *OpenAddressingHashMap[V]) Has(key []byte) bool {
	_, ok := m.Get(key)
	return ok
}

// Delete leaves a tombstone so later keys in the probe chain stay reachable.
// The deleted key/value references are cleared immediately.
func (m *OpenAddressingHashMap[V]) Delete(key []byte) bool {
	if m == nil || len(m.slots) == 0 {
		return false
	}
	if found, _ := m.find(key); found >= 0 {
		m.slots[found] = slot[V]{state: tombstone}
		m.size--
		m.tombstones++
		return true
	}
	return false
}

func (m *OpenAddressingHashMap[V]) Size() int {
	if m == nil {
		return 0
	}
	return m.size
}

func (m *OpenAddressingHashMap[V]) Capacity() int {
	if m == nil {
		return 0
	}
	return len(m.slots)
}

func (m *OpenAddressingHashMap[V]) LoadFactor() float64 {
	if m == nil || len(m.slots) == 0 {
		return 0
	}
	return float64(m.size) / float64(len(m.slots))
}

func (m *OpenAddressingHashMap[V]) Tombstones() int {
	if m == nil {
		return 0
	}
	return m.tombstones
}

// Clear releases stored key/value references but retains slot capacity.
// Clearing a nil receiver is a no-op; a zero-value map gains default slots.
func (m *OpenAddressingHashMap[V]) Clear() {
	if m == nil {
		return
	}
	m.ensureSlots()
	clear(m.slots)
	m.size = 0
	m.tombstones = 0
}

// Entries returns a sorted copied snapshot; generic values are shallow copies.
func (m *OpenAddressingHashMap[V]) Entries() []Entry[V] {
	if m == nil || m.size == 0 {
		return nil
	}
	entries := make([]Entry[V], 0, m.size)
	for _, current := range m.slots {
		if current.state == occupied {
			entries = append(entries, Entry[V]{Key: bytes.Clone(current.key), Value: current.value})
		}
	}
	sort.Slice(entries, func(i, j int) bool {
		return bytes.Compare(entries[i].Key, entries[j].Key) < 0
	})
	return entries
}

func (m *OpenAddressingHashMap[V]) Keys() [][]byte {
	entries := m.Entries()
	if len(entries) == 0 {
		return nil
	}
	keys := make([][]byte, len(entries))
	for i, entry := range entries {
		keys[i] = entry.Key
	}
	return keys
}

// Clone preserves the current slot layout and tombstones while copying keys.
func (m *OpenAddressingHashMap[V]) Clone() *OpenAddressingHashMap[V] {
	if m == nil {
		return New[V]()
	}
	clone := &OpenAddressingHashMap[V]{slots: make([]slot[V], len(m.slots)), size: m.size, tombstones: m.tombstones, limit: m.limit}
	for i, current := range m.slots {
		clone.slots[i] = current
		if current.state == occupied {
			clone.slots[i].key = bytes.Clone(current.key)
		}
	}
	return clone
}
