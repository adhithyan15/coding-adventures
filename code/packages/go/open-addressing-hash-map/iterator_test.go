package openaddressinghashmap

import (
	"bytes"
	"testing"
)

func TestIteratorSnapshotContract(t *testing.T) {
	var nilMap *OpenAddressingHashMap[*int]
	if _, ok := nilMap.Iterator().Next(); ok {
		t.Fatal("nil map must be empty")
	}
	var nilCursor *Iterator[*int]
	if _, ok := nilCursor.Next(); ok {
		t.Fatal("nil cursor must be empty")
	}
	var zero OpenAddressingHashMap[*int]
	if _, ok := zero.Iterator().Next(); ok {
		t.Fatal("zero map must be empty")
	}
	if zero.Capacity() != 0 {
		t.Fatal("iterator initialized zero map")
	}
	m := New[*int]()
	if _, ok := m.Iterator().Next(); ok {
		t.Fatal("new map must be empty")
	}
	value := 7
	set := func(key []byte) {
		if err := m.Set(key, &value); err != nil {
			t.Fatal(err)
		}
	}
	set([]byte{0xff})
	set([]byte{0})
	set(nil)
	cursor := m.Iterator()
	first, ok := cursor.Next()
	if !ok || len(first.Key) != 0 || first.Value != &value {
		t.Fatal("first snapshot entry")
	}
	if first.Key != nil {
		t.Fatal("nil key identity was lost")
	}
	first.Key = append(first.Key, 1)
	set([]byte{1})
	m.Delete([]byte{0})
	value = 8 // Generic values are deliberately shallow copies.
	// Copying the cursor value exposes whether Next returns its internal key.
	copyProbe := m.Iterator()
	replay := *copyProbe
	probe, ok := copyProbe.Next()
	if !ok || len(probe.Key) != 0 {
		t.Fatal("probe first entry")
	}
	probe, ok = copyProbe.Next()
	if !ok || !bytes.Equal(probe.Key, []byte{1}) {
		t.Fatal("probe second entry")
	}
	probe.Key[0] = 42
	_, _ = replay.Next()
	replayed, ok := replay.Next()
	if !ok || !bytes.Equal(replayed.Key, []byte{1}) {
		t.Fatal("Next aliased cursor snapshot key")
	}
	second, ok := cursor.Next()
	if !ok || !bytes.Equal(second.Key, []byte{0}) || *second.Value != 8 {
		t.Fatal("snapshot changed after map mutation")
	}
	second.Key[0] = 99
	third, ok := cursor.Next()
	if !ok || !bytes.Equal(third.Key, []byte{0xff}) {
		t.Fatal("sorted final snapshot entry")
	}
	if _, ok := cursor.Next(); ok {
		t.Fatal("cursor must be exhausted")
	}
	if _, ok := cursor.Next(); ok {
		t.Fatal("exhaustion must be stable")
	}
	set([]byte{2})
	if _, ok := cursor.Next(); ok {
		t.Fatal("later insertion revived exhausted cursor")
	}
	if m.Has([]byte{0}) || !m.Has([]byte{1}) || !m.Has([]byte{0xff}) {
		t.Fatal("cursor write touched map")
	}
	fresh := m.Iterator()
	if entry, ok := fresh.Next(); !ok || len(entry.Key) != 0 {
		t.Fatal("fresh cursor first entry")
	}
	if entry, ok := fresh.Next(); !ok || !bytes.Equal(entry.Key, []byte{1}) {
		t.Fatal("fresh cursor misses insertion")
	}
	beforeClear := m.Iterator()
	m.Clear()
	for _, want := range [][]byte{nil, {1}, {2}, {0xff}} {
		entry, ok := beforeClear.Next()
		if !ok || !bytes.Equal(entry.Key, want) {
			t.Fatal("clear changed captured cursor")
		}
	}
	if _, ok := beforeClear.Next(); ok {
		t.Fatal("clear cursor should exhaust")
	}
	if _, ok := m.Iterator().Next(); ok {
		t.Fatal("fresh cursor after clear should be empty")
	}

}

func TestIteratorSurvivesResize(t *testing.T) {
	m, err := NewWithCapacity[int](2)
	if err != nil {
		t.Fatal(err)
	}
	set := func(key []byte, value int) {
		if err := m.Set(key, value); err != nil {
			t.Fatal(err)
		}
	}
	set([]byte{4}, 4)
	cursor := m.Iterator()
	before := m.Capacity()
	set([]byte{5}, 5)
	set([]byte{6}, 6)
	if m.Capacity() <= before {
		t.Fatal("fixture did not resize")
	}
	entry, ok := cursor.Next()
	if !ok || !bytes.Equal(entry.Key, []byte{4}) || entry.Value != 4 {
		t.Fatal("resize changed captured cursor")
	}
	if _, ok := cursor.Next(); ok {
		t.Fatal("resize added entry to cursor")
	}
}
