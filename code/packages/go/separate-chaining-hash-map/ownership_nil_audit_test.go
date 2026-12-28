package separatechaininghashmap

import (
	"bytes"
	"testing"
)

func TestOwnershipNilMatrixAudit(t *testing.T) {
	var nilMap *SeparateChainingHashMap[*int]
	if nilMap.Size() != 0 || nilMap.Has(nil) || nilMap.Delete(nil) || len(nilMap.Keys()) != 0 || len(nilMap.Entries()) != 0 {
		t.Fatal("nil reads")
	}
	if v, ok := nilMap.Get(nil); ok || v != nil {
		t.Fatal("nil Get")
	}
	if _, ok := nilMap.Iterator().Next(); ok {
		t.Fatal("nil Iterator")
	}
	if nilMap.Clone().Size() != 0 {
		t.Fatal("nil Clone")
	}
	assertPanic := func(f func()) {
		t.Helper()
		defer func() {
			if recover() == nil {
				t.Error("nil mutator must panic")
			}
		}()
		f()
	}
	assertPanic(func() { nilMap.Set(nil, nil) })
	assertPanic(func() { nilMap.Clear() })
	var zero SeparateChainingHashMap[*int]
	if zero.Size() != 0 || zero.Has(nil) || len(zero.Entries()) != 0 {
		t.Fatal("zero reads")
	}
	if zero.Capacity() != 0 {
		t.Fatal("zero capacity")
	}
	var clearZero SeparateChainingHashMap[int]
	clearZero.Clear()
	if clearZero.Capacity() != DefaultBucketCapacity {
		t.Fatal("zero Clear capacity")
	}
	value := 7
	set := func(key []byte) { zero.Set(key, &value) }
	key := []byte{1, 0xff}
	set(key)
	key[0] = 9
	if !zero.Has([]byte{1, 0xff}) || zero.Has(key) {
		t.Fatal("Set did not own key bytes")
	}
	set(nil)
	set([]byte{})
	if zero.Size() != 2 {
		t.Fatal("nil and empty keys must have one identity")
	}
	if got, ok := zero.Get(nil); !ok || got != &value {
		t.Fatal("empty key lookup")
	}
	entries := zero.Entries()
	if len(entries) != 2 || len(entries[0].Key) != 0 || !bytes.Equal(entries[1].Key, []byte{1, 0xff}) {
		t.Fatal("sorted Entries")
	}
	if entries[1].Value != &value {
		t.Fatal("Entries value must be shallow")
	}
	entries[1].Key[0] = 3
	keys := zero.Keys()
	if len(keys) != 2 || !bytes.Equal(keys[1], []byte{1, 0xff}) {
		t.Fatal("sorted Keys")
	}
	keys[1][0] = 4
	if !zero.Has([]byte{1, 0xff}) {
		t.Fatal("returned key touched map")
	}
	cursor := zero.Iterator()
	first, ok := cursor.Next()
	if !ok || len(first.Key) != 0 {
		t.Fatal("cursor first")
	}
	second, ok := cursor.Next()
	if !ok || !bytes.Equal(second.Key, []byte{1, 0xff}) {
		t.Fatal("cursor second")
	}
	if first.Value != &value || second.Value != &value {
		t.Fatal("Iterator values must be shallow")
	}
	second.Key[0] = 5
	clone := zero.Clone()
	zero.Clear()
	value = 8
	if *entries[1].Value != 8 || *second.Value != 8 {
		t.Fatal("snapshot value references should remain shallow")
	}
	if clone.Size() != 2 || !clone.Has([]byte{1, 0xff}) {
		t.Fatal("Clone key/state independence")
	}
	if got, ok := clone.Get([]byte{1, 0xff}); !ok || got != &value || *got != 8 {
		t.Fatal("Clone values must be shallow")
	}
	if _, ok := cursor.Next(); ok {
		t.Fatal("cursor exhaustion")
	}
	if zero.Size() != 0 {
		t.Fatal("Clear")
	}
}
