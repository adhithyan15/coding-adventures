package separatechaininghashmap

import "bytes"

// Iterator traverses a sorted, detached snapshot of the map at creation.
// Values are shallow copies; each returned key is copied again on Next.
type Iterator[V any] struct {
	entries []Entry[V]
	index   int
}

// Iterator captures the map's current sorted entries. Nil and zero-value maps
// yield an empty cursor without initializing the map.
func (m *SeparateChainingHashMap[V]) Iterator() *Iterator[V] {
	return &Iterator[V]{entries: m.Entries()}
}

// Next returns one entry, then advances. Exhaustion is stable.
func (it *Iterator[V]) Next() (Entry[V], bool) {
	if it == nil || it.index >= len(it.entries) {
		return Entry[V]{}, false
	}
	entry := it.entries[it.index]
	it.index++
	return Entry[V]{Key: bytes.Clone(entry.Key), Value: entry.Value}, true
}
