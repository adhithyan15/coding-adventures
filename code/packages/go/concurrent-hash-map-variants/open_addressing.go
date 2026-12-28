package concurrenthashmapvariants

import (
	oa "github.com/adhithyan15/coding-adventures/code/packages/go/open-addressing-hash-map"
	"sync"
)

// ConcurrentOpenAddressingHashMap locks each operation on a probing map.
// Do not copy a value after first use; Clone creates independent state/lock.
type ConcurrentOpenAddressingHashMap[V any] struct {
	mu      sync.RWMutex
	backend *oa.OpenAddressingHashMap[V]
}

func NewConcurrentOpenAddressingHashMap[V any]() *ConcurrentOpenAddressingHashMap[V] {
	return &ConcurrentOpenAddressingHashMap[V]{backend: oa.New[V]()}
}
func NewConcurrentOpenAddressingHashMapWithCapacity[V any](capacity int) (*ConcurrentOpenAddressingHashMap[V], error) {
	backend, err := oa.NewWithCapacity[V](capacity)
	if err != nil {
		return nil, err
	}
	return &ConcurrentOpenAddressingHashMap[V]{backend: backend}, nil
}
func (m *ConcurrentOpenAddressingHashMap[V]) ensureBackend() {
	if m.backend == nil {
		m.backend = oa.New[V]()
	}
}

// Set propagates backend errors; nil receiver returns oa.ErrNilMap.
func (m *ConcurrentOpenAddressingHashMap[V]) Set(key []byte, value V) error {
	if m == nil {
		return oa.ErrNilMap
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	m.ensureBackend()
	return m.backend.Set(key, value)
}
func (m *ConcurrentOpenAddressingHashMap[V]) Get(key []byte) (V, bool) {
	if m == nil {
		var zero V
		return zero, false
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.Get(key)
}
func (m *ConcurrentOpenAddressingHashMap[V]) Has(key []byte) bool {
	if m == nil {
		return false
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.Has(key)
}
func (m *ConcurrentOpenAddressingHashMap[V]) Delete(key []byte) bool {
	if m == nil {
		return false
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.backend.Delete(key)
}
func (m *ConcurrentOpenAddressingHashMap[V]) Size() int {
	if m == nil {
		return 0
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.Size()
}
func (m *ConcurrentOpenAddressingHashMap[V]) Capacity() int {
	if m == nil {
		return 0
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.Capacity()
}
func (m *ConcurrentOpenAddressingHashMap[V]) LoadFactor() float64 {
	if m == nil {
		return 0
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.LoadFactor()
}
func (m *ConcurrentOpenAddressingHashMap[V]) Tombstones() int {
	if m == nil {
		return 0
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.Tombstones()
}

// Clear retains capacity and removes tombstones; nil receiver is a no-op.
func (m *ConcurrentOpenAddressingHashMap[V]) Clear() {
	if m == nil {
		return
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	m.ensureBackend()
	m.backend.Clear()
}
func (m *ConcurrentOpenAddressingHashMap[V]) Keys() [][]byte {
	if m == nil {
		return nil
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.backend.Keys()
}
func (m *ConcurrentOpenAddressingHashMap[V]) Entries() []Entry[V] {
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
func (m *ConcurrentOpenAddressingHashMap[V]) Clone() *ConcurrentOpenAddressingHashMap[V] {
	if m == nil {
		return NewConcurrentOpenAddressingHashMap[V]()
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return &ConcurrentOpenAddressingHashMap[V]{backend: m.backend.Clone()}
}

// Iterator captures the backend snapshot under RLock, then releases it.
func (m *ConcurrentOpenAddressingHashMap[V]) Iterator() *Iterator[V] {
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
