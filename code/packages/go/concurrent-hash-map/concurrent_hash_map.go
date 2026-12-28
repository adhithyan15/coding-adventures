// Package concurrenthashmap provides an opt-in synchronized byte-key HashMap.
package concurrenthashmap

import (
	"sync"

	hashmap "github.com/adhithyan15/coding-adventures/code/packages/go/hash-map"
)

// Entry copies its key bytes from the map. Generic values are shallow copies.
type Entry[V any] struct {
	Key   []byte
	Value V
}

// ConcurrentHashMap serializes operations on the existing HashMap adapter.
// Do not copy a live ConcurrentHashMap value; use Clone instead.
type ConcurrentHashMap[V any] struct {
	mu    sync.RWMutex
	inner *hashmap.HashMap[V]
}

func New[V any]() *ConcurrentHashMap[V] { return &ConcurrentHashMap[V]{inner: hashmap.New[V]()} }

// Set copies key bytes under the write lock. A nil receiver panics.
func (m *ConcurrentHashMap[V]) Set(key []byte, value V) {
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.inner == nil {
		m.inner = hashmap.New[V]()
	}
	m.inner.Set(key, value)
}
func (m *ConcurrentHashMap[V]) Get(key []byte) (V, bool) {
	if m == nil {
		var zero V
		return zero, false
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.inner.Get(key)
}
func (m *ConcurrentHashMap[V]) Has(key []byte) bool {
	if m == nil {
		return false
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.inner.Has(key)
}
func (m *ConcurrentHashMap[V]) Delete(key []byte) bool {
	if m == nil {
		return false
	}
	m.mu.Lock()
	defer m.mu.Unlock()
	return m.inner.Delete(key)
}
func (m *ConcurrentHashMap[V]) Size() int {
	if m == nil {
		return 0
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.inner.Size()
}

// Clear removes entries under the write lock. A nil receiver panics.
func (m *ConcurrentHashMap[V]) Clear() {
	m.mu.Lock()
	defer m.mu.Unlock()
	if m.inner == nil {
		m.inner = hashmap.New[V]()
		return
	}
	m.inner.Clear()
}
func (m *ConcurrentHashMap[V]) Keys() [][]byte {
	if m == nil {
		return nil
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return m.inner.Keys()
}
func (m *ConcurrentHashMap[V]) Entries() []Entry[V] {
	if m == nil {
		return nil
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	raw := m.inner.Entries()
	if len(raw) == 0 {
		return nil
	}
	out := make([]Entry[V], len(raw))
	for i, e := range raw {
		out[i] = Entry[V]{Key: e.Key, Value: e.Value}
	}
	return out
}

// Clone returns a detached map with a distinct lock and copied key storage.
func (m *ConcurrentHashMap[V]) Clone() *ConcurrentHashMap[V] {
	if m == nil {
		return New[V]()
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return &ConcurrentHashMap[V]{inner: m.inner.Clone()}
}

// Iterator captures a sorted detached snapshot under the read lock.
func (m *ConcurrentHashMap[V]) Iterator() *Iterator[V] {
	if m == nil {
		return &Iterator[V]{}
	}
	m.mu.RLock()
	defer m.mu.RUnlock()
	return &Iterator[V]{inner: m.inner.Iterator()}
}

// Iterator's Next is not synchronized for use by multiple goroutines at once.
type Iterator[V any] struct{ inner *hashmap.Iterator[V] }

func (it *Iterator[V]) Next() (Entry[V], bool) {
	if it == nil || it.inner == nil {
		return Entry[V]{}, false
	}
	raw, ok := it.inner.Next()
	if !ok {
		return Entry[V]{}, false
	}
	return Entry[V]{Key: raw.Key, Value: raw.Value}, true
}
