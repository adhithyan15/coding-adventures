// Package concurrenthashmapvariants provides opt-in synchronized wrappers for
// the repository's separate-chaining and open-addressing byte-key maps.
package concurrenthashmapvariants

// Entry owns its key bytes. Generic values are shallow copies.
type Entry[V any] struct {
	Key   []byte
	Value V
}

// Iterator traverses a detached sorted snapshot. Concurrent Next calls on the
// same iterator are not synchronized.
type Iterator[V any] struct{ next func() (Entry[V], bool) }

func (it *Iterator[V]) Next() (Entry[V], bool) {
	if it == nil || it.next == nil {
		return Entry[V]{}, false
	}
	return it.next()
}
