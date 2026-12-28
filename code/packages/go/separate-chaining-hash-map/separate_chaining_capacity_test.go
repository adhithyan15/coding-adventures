package separatechaininghashmap

import (
	"bytes"
	"errors"
	"testing"
)

func TestSeparateChainingCapacityAndGrowth(t *testing.T) {
	defaultMap := New[int]()
	if defaultMap.Capacity() != DefaultBucketCapacity || defaultMap.Size() != 0 || defaultMap.LoadFactor() != 0 {
		t.Fatal("default constructor capacity")
	}
	for _, invalid := range []int{-1, 0, MaxBucketCapacity + 1} {
		m, err := NewWithCapacity[int](invalid)
		if m != nil || !errors.Is(err, ErrInvalidCapacity) {
			t.Fatalf("NewWithCapacity(%d) = (%v,%v), want nil/ErrInvalidCapacity", invalid, m, err)
		}
	}
	maximum, err := NewWithCapacity[int](MaxBucketCapacity)
	if err != nil || maximum.Capacity() != MaxBucketCapacity {
		t.Fatalf("maximum capacity = (%v,%v)", maximum, err)
	}
	if nextBucketCapacity(MaxBucketCapacity-1) != MaxBucketCapacity || nextBucketCapacity(MaxBucketCapacity) != MaxBucketCapacity {
		t.Fatal("capacity clamp or maximum no-grow boundary failed")
	}

	m, err := NewWithCapacity[int](1)
	if err != nil {
		t.Fatal(err)
	}
	m.Set([]byte("a"), 1)
	if m.Capacity() != 1 || m.LoadFactor() != 1 {
		t.Fatal("one entry should fill but not grow capacity one")
	}
	m.Set([]byte("a"), 2)
	if m.Capacity() != 1 || m.Size() != 1 {
		t.Fatal("overwrite should not grow")
	}
	m.Set([]byte("b"), 3)
	if m.Capacity() != 2 || m.LoadFactor() != 1 {
		t.Fatal("next distinct entry should grow from one to two")
	}
	m.Set([]byte("c"), 4)
	if m.Capacity() != 4 || m.LoadFactor() != .75 {
		t.Fatal("next distinct entry should grow from two to four")
	}
	if got, ok := m.Get([]byte("a")); !ok || got != 2 {
		t.Fatal("rehash lost overwritten entry")
	}
	clone := m.Clone()
	if clone.Capacity() != 4 || clone.Size() != 3 {
		t.Fatal("clone did not preserve initialized capacity")
	}
	m.Clear()
	if m.Capacity() != 4 || m.Size() != 0 || clone.Size() != 3 {
		t.Fatal("clear should retain capacity and leave clone independent")
	}
	odd, err := NewWithCapacity[int](3)
	if err != nil {
		t.Fatal(err)
	}
	for _, key := range []string{"a", "b", "c"} {
		odd.Set([]byte(key), 1)
	}
	if odd.Capacity() != 3 {
		t.Fatal("non-power-of-two capacity grew early")
	}
	odd.Set([]byte("d"), 1)
	if odd.Capacity() != 6 || odd.Size() != 4 {
		t.Fatal("non-power-of-two capacity did not double")
	}
}

func TestSeparateChainingForcedBucketDeletion(t *testing.T) {
	// These one-byte FNV-1a keys share their low two hash bits, so all occupy
	// one bucket at capacity four. The literal index also checks DT17 wiring.
	keys := [][]byte{{0}, {4}, {8}}
	for _, key := range keys {
		if bucketIndex(key, 4) != 3 {
			t.Fatalf("key %x no longer hashes to bucket 3", key)
		}
	}
	if bucketIndex(nil, 16) != 5 || bucketIndex([]byte("a"), 16) != 12 {
		t.Fatal("fixed FNV-1a-32 vectors changed")
	}
	for removed := range keys {
		m, err := NewWithCapacity[int](4)
		if err != nil {
			t.Fatal(err)
		}
		for i, key := range keys {
			m.Set(key, i+1)
		}
		if len(m.buckets[3]) != 3 || m.Capacity() != 4 {
			t.Fatal("forced chain did not form")
		}
		if !m.Delete(keys[removed]) || m.Delete(keys[removed]) || len(m.buckets[3]) != 2 {
			t.Fatalf("delete position %d failed", removed)
		}
		for i, key := range keys {
			got, ok := m.Get(key)
			if ok != (i != removed) || (ok && got != i+1) {
				t.Fatalf("delete position %d corrupted key %x", removed, key)
			}
		}
		if tail := m.buckets[3][:cap(m.buckets[3])][2]; tail.Key != nil || tail.Value != 0 {
			t.Fatal("deleted chain tail retained references")
		}
	}
}

func TestSeparateChainingKeyCopiesAndSortedSnapshots(t *testing.T) {
	m := New[int]()
	key := []byte{0, 255}
	m.Set(key, 7)
	key[1] = 0
	m.Set(nil, 1)
	m.Set([]byte{}, 2)
	m.Set([]byte("a"), 3)
	m.Set([]byte{255}, 4)
	if m.Size() != 4 || !m.Has([]byte{0, 255}) || m.Has(key) {
		t.Fatal("key identity or input copy failed")
	}
	want := [][]byte{nil, {0, 255}, []byte("a"), {255}}
	keys, entries := m.Keys(), m.Entries()
	for i := range want {
		if !bytes.Equal(keys[i], want[i]) || !bytes.Equal(entries[i].Key, want[i]) {
			t.Fatalf("sorted position %d = %x/%x, want %x", i, keys[i], entries[i].Key, want[i])
		}
	}
	keys[1][0] = 7
	entries[2].Key[0] = 8
	if !m.Has([]byte{0, 255}) || !m.Has([]byte("a")) {
		t.Fatal("returned key slices alias map storage")
	}
	clone := m.Clone()
	clone.Delete(nil)
	clone.Set([]byte{0, 255}, 9)
	if !m.Has(nil) || m.Size() != 4 || clone.Size() != 3 {
		t.Fatal("clone mutation changed original")
	}
	if value, ok := m.Get([]byte{0, 255}); !ok || value != 7 {
		t.Fatal("clone overwrote original value")
	}
}
