package concurrenthashmapvariants

import (
	chain "github.com/adhithyan15/coding-adventures/code/packages/go/separate-chaining-hash-map"
	"sync"
)

// ConcurrentSeparateChainingHashMap locks each operation on a chaining map.
// Do not copy a value after first use; Clone creates independent state/lock.
type ConcurrentSeparateChainingHashMap[V any] struct {
	mu      sync.RWMutex
	backend *chain.SeparateChainingHashMap[V]
}

func NewConcurrentSeparateChainingHashMap[V any]() *ConcurrentSeparateChainingHashMap[V] {
	return &ConcurrentSeparateChainingHashMap[V]{backend: chain.New[V]()}
}
func NewConcurrentSeparateChainingHashMapWithCapacity[V any](capacity int) (*ConcurrentSeparateChainingHashMap[V], error) {
	backend, err := chain.NewWithCapacity[V](capacity)
	if err != nil {
		return nil, err
	}
	return &ConcurrentSeparateChainingHashMap[V]{backend: backend}, nil
}
func (m *ConcurrentSeparateChainingHashMap[V]) ensureBackend() {
	if m.backend == nil {
		m.backend = chain.New[V]()
	}
}

// Set copies key bytes on distinct insertion. Nil receiver panics like the backend.
func (m *ConcurrentSeparateChainingHashMap[V]) Set(key []byte, value V) {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.ensureBackend()
	m.backend.Set(key, value)
}
func (m *ConcurrentSeparateChainingHashMap[V]) Get(key []byte) (V, bool) {
	if m == nil {
		var zero V
		return zero, false
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.Get(key)
}
func (m *ConcurrentSeparateChainingHashMap[V]) Has(key []byte) bool {
	if m == nil {
		return false
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.Has(key)
}
func (m *ConcurrentSeparateChainingHashMap[V]) Delete(key []byte) bool {
	if m == nil {
		return false
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.backend.Delete(key)
}
func (m *ConcurrentSeparateChainingHashMap[V]) Size() int {
	if m == nil {
		return 0
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.Size()
}
func (m *ConcurrentSeparateChainingHashMap[V]) Capacity() int {
	if m == nil {
		return 0
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.Capacity()
}
func (m *ConcurrentSeparateChainingHashMap[V]) LoadFactor() float64 {
	if m == nil {
		return 0
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.LoadFactor()
}

// Clear retains the backend's current capacity. Nil receiver panics.
func (m *ConcurrentSeparateChainingHashMap[V]) Clear() {
	m.mu.Lock()
	defer m.mu.Unlock()
	m.ensureBackend()
	m.backend.Clear()
}
func (m *ConcurrentSeparateChainingHashMap[V]) Keys() [][]byte {
	if m == nil {
		return nil
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.Keys()
}
func (m *ConcurrentSeparateChainingHashMap[V]) Entries() []Entry[V] {
	if m == nil {
		return nil
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	raw := m.backend.Entries()
	if len(raw) == 0 {
		return nil
	}
	out := make([]Entry[V], len(raw))
	for i, e := range raw {
		out[i] = Entry[V]{e.Key, e.Value}
	}
	return out
}
func (m *ConcurrentSeparateChainingHashMap[V]) Clone() *ConcurrentSeparateChainingHashMap[V] {
	if m == nil {
		return NewConcurrentSeparateChainingHashMap[V]()
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return &ConcurrentSeparateChainingHashMap[V]{backend: m.backend.Clone()}
}

// Iterator captures the backend snapshot under RLock, then releases it.
func (m *ConcurrentSeparateChainingHashMap[V]) Iterator() *Iterator[V] {
	if m == nil {
		return &Iterator[V]{}
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	inner := m.backend.Iterator()
	return &Iterator[V]{next: func() (Entry[V], bool) {
		e, ok := inner.Next()
		if !ok {
			return Entry[V]{}, false
		}
		return Entry[V]{e.Key, e.Value}, true
	}}
}
