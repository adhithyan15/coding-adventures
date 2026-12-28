// Package separatechaininghashmap implements a byte-key hash map with
// independently allocated bucket chains and DT17 FNV-1a-32 bucket selection.
package separatechaininghashmap

import (
	"bytes"
	"errors"
	"fmt"
	"sort"

	hashfunctions "github.com/adhithyan15/coding-adventures/code/packages/go/hash-functions"
)

const (
	DefaultBucketCapacity = 16
	MaxBucketCapacity     = 1 << 20
)

// ErrInvalidCapacity marks a constructor bucket count outside 1..MaxBucketCapacity.
var ErrInvalidCapacity = errors.New("invalid separate-chaining bucket capacity")

type Entry[V any] struct {
	Key   []byte
	Value V
}

// SeparateChainingHashMap stores each hash bucket as a slice of entries.
// Keys are copied; generic values are assigned shallowly. It is not safe for
// concurrent mutation or concurrent read/write without external locking.
type SeparateChainingHashMap[V any] struct {
	buckets [][]Entry[V]
	size    int
}

// New constructs an empty map with DefaultBucketCapacity buckets.
func New[V any]() *SeparateChainingHashMap[V] {
	return &SeparateChainingHashMap[V]{buckets: make([][]Entry[V], DefaultBucketCapacity)}
}

// NewWithCapacity constructs an empty map with a checked initial bucket count.
func NewWithCapacity[V any](capacity int) (*SeparateChainingHashMap[V], error) {
	if capacity < 1 || capacity > MaxBucketCapacity {
		return nil, fmt.Errorf("%w: %d (want 1..%d)", ErrInvalidCapacity, capacity, MaxBucketCapacity)
	}
	return &SeparateChainingHashMap[V]{buckets: make([][]Entry[V], capacity)}, nil
}

func (m *SeparateChainingHashMap[V]) ensureBuckets() {
	if len(m.buckets) == 0 {
		m.buckets = make([][]Entry[V], DefaultBucketCapacity)
	}
}

func bucketIndex(key []byte, capacity int) int {
	return int(hashfunctions.Fnv1a32(key) % uint32(capacity))
}

func nextBucketCapacity(capacity int) int {
	if capacity >= MaxBucketCapacity {
		return capacity
	}
	if capacity > MaxBucketCapacity/2 {
		return MaxBucketCapacity
	}
	return capacity * 2
}

func (m *SeparateChainingHashMap[V]) grow(capacity int) {
	buckets := make([][]Entry[V], capacity)
	for _, chain := range m.buckets {
		for _, entry := range chain {
			index := bucketIndex(entry.Key, capacity)
			buckets[index] = append(buckets[index], entry)
		}
	}
	m.buckets = buckets
}

// Set inserts or overwrites a byte key. It copies the key on first insertion.
// Growth occurs before a new key would exceed load factor one, until bucket
// count reaches MaxBucketCapacity; longer chains remain allowed afterward.
func (m *SeparateChainingHashMap[V]) Set(key []byte, value V) {
	m.ensureBuckets()
	index := bucketIndex(key, len(m.buckets))
	for i := range m.buckets[index] {
		if bytes.Equal(m.buckets[index][i].Key, key) {
			m.buckets[index][i].Value = value
			return
		}
	}
	if m.size >= len(m.buckets) {
		if next := nextBucketCapacity(len(m.buckets)); next > len(m.buckets) {
			m.grow(next)
			index = bucketIndex(key, len(m.buckets))
		}
	}
	m.buckets[index] = append(m.buckets[index], Entry[V]{Key: bytes.Clone(key), Value: value})
	m.size++
}

func (m *SeparateChainingHashMap[V]) Get(key []byte) (V, bool) {
	if m != nil && len(m.buckets) != 0 {
		for _, entry := range m.buckets[bucketIndex(key, len(m.buckets))] {
			if bytes.Equal(entry.Key, key) {
				return entry.Value, true
			}
		}
	}
	var zero V
	return zero, false
}

func (m *SeparateChainingHashMap[V]) Has(key []byte) bool {
	_, ok := m.Get(key)
	return ok
}

// Delete removes a key and releases references in the vacated chain slot.
func (m *SeparateChainingHashMap[V]) Delete(key []byte) bool {
	if m == nil || len(m.buckets) == 0 {
		return false
	}
	index := bucketIndex(key, len(m.buckets))
	chain := m.buckets[index]
	for i := range chain {
		if bytes.Equal(chain[i].Key, key) {
			copy(chain[i:], chain[i+1:])
			var zero Entry[V]
			chain[len(chain)-1] = zero
			m.buckets[index] = chain[:len(chain)-1]
			m.size--
			return true
		}
	}
	return false
}

func (m *SeparateChainingHashMap[V]) Size() int {
	if m == nil {
		return 0
	}
	return m.size
}

func (m *SeparateChainingHashMap[V]) Capacity() int {
	if m == nil {
		return 0
	}
	return len(m.buckets)
}

func (m *SeparateChainingHashMap[V]) LoadFactor() float64 {
	if m == nil || len(m.buckets) == 0 {
		return 0
	}
	return float64(m.size) / float64(len(m.buckets))
}

// Clear removes every entry while retaining the current bucket capacity.
func (m *SeparateChainingHashMap[V]) Clear() {
	m.ensureBuckets()
	for i := range m.buckets {
		m.buckets[i] = nil
	}
	m.size = 0
}

// Entries returns sorted copied key/value pairs. Values are shallow copies.
func (m *SeparateChainingHashMap[V]) Entries() []Entry[V] {
	if m == nil || m.size == 0 {
		return nil
	}
	entries := make([]Entry[V], 0, m.size)
	for _, chain := range m.buckets {
		for _, entry := range chain {
			entries = append(entries, Entry[V]{Key: bytes.Clone(entry.Key), Value: entry.Value})
		}
	}
	sort.Slice(entries, func(i, j int) bool {
		return bytes.Compare(entries[i].Key, entries[j].Key) < 0
	})
	return entries
}

func (m *SeparateChainingHashMap[V]) Keys() [][]byte {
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

// Clone duplicates bucket and key storage, but assigns generic values shallowly.
func (m *SeparateChainingHashMap[V]) Clone() *SeparateChainingHashMap[V] {
	if m == nil {
		return New[V]()
	}
	clone := &SeparateChainingHashMap[V]{buckets: make([][]Entry[V], len(m.buckets)), size: m.size}
	for i, chain := range m.buckets {
		clone.buckets[i] = make([]Entry[V], len(chain))
		for j, entry := range chain {
			clone.buckets[i][j] = Entry[V]{Key: bytes.Clone(entry.Key), Value: entry.Value}
		}
	}
	return clone
}
