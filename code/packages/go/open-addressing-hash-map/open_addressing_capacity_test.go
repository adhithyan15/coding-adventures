package openaddressinghashmap

import (
	"bytes"
	"errors"
	"reflect"
	"testing"
)

func TestOpenAddressingCapacityAndGrowth(t *testing.T) {
	defaultMap := New[int]()
	if defaultMap.Capacity() != DefaultSlotCapacity || defaultMap.Size() != 0 || defaultMap.LoadFactor() != 0 {
		t.Fatal("default constructor capacity")
	}
	for _, invalid := range []int{-1, 0, MaxSlotCapacity + 1} {
		m, err := NewWithCapacity[int](invalid)
		if m != nil || !errors.Is(err, ErrInvalidCapacity) {
			t.Fatalf("NewWithCapacity(%d) = (%v,%v), want nil/ErrInvalidCapacity", invalid, m, err)
		}
	}
	maximum, err := NewWithCapacity[int](MaxSlotCapacity)
	if err != nil || maximum.Capacity() != MaxSlotCapacity {
		t.Fatal("maximum capacity rejected")
	}
	if nextSlotCapacity(MaxSlotCapacity-1, MaxSlotCapacity) != MaxSlotCapacity || nextSlotCapacity(MaxSlotCapacity, MaxSlotCapacity) != MaxSlotCapacity {
		t.Fatal("capacity clamp or max no-grow boundary")
	}
	if invalid, err := newWithLimit[int](4, 3); invalid != nil || !errors.Is(err, ErrInvalidCapacity) {
		t.Fatal("private limit constructor accepted initial > limit")
	}

	one, err := NewWithCapacity[int](1)
	if err != nil {
		t.Fatal(err)
	}
	if err := one.Set([]byte("a"), 1); err != nil || one.Capacity() != 2 || one.LoadFactor() != .5 {
		t.Fatal("capacity one first insert should grow to two")
	}
	if err := one.Set([]byte("a"), 2); err != nil || one.Capacity() != 2 || one.Size() != 1 {
		t.Fatal("overwrite should not grow")
	}
	if err := one.Set([]byte("b"), 3); err != nil || one.Capacity() != 4 || one.LoadFactor() != .5 {
		t.Fatal("capacity two second distinct insert should grow to four")
	}
	three, err := NewWithCapacity[int](3)
	if err != nil {
		t.Fatal(err)
	}
	for _, key := range []string{"a", "b"} {
		if err := three.Set([]byte(key), 1); err != nil {
			t.Fatal(err)
		}
	}
	if three.Capacity() != 3 || three.LoadFactor() != 2.0/3.0 {
		t.Fatal("capacity three grew before prospective load exceeded three quarters")
	}
	if err := three.Set([]byte("c"), 1); err != nil || three.Capacity() != 6 || three.LoadFactor() != .5 {
		t.Fatal("capacity three third distinct insert should grow to six")
	}
}

func TestOpenAddressingTombstonesAndFullTable(t *testing.T) {
	// All five keys hash to slot three at capacity four. Linear probing wraps
	// into slots zero, one and two after the first key.
	keys := [][]byte{{0}, {4}, {8}, {12}, {16}}
	for _, key := range keys {
		if homeSlot(key, 4) != 3 {
			t.Fatalf("key %x no longer hashes to slot three", key)
		}
	}
	for removed := 0; removed < 3; removed++ {
		m, err := newWithLimit[int](4, 4)
		if err != nil {
			t.Fatal(err)
		}
		for i := 0; i < 3; i++ {
			if err := m.Set(keys[i], i+1); err != nil {
				t.Fatal(err)
			}
		}
		if !m.Delete(keys[removed]) || m.Delete(keys[removed]) || m.Tombstones() != 1 {
			t.Fatalf("delete position %d did not create exactly one tombstone", removed)
		}
		position := (3 + removed) % 4
		if m.slots[position].state != tombstone || m.slots[position].key != nil || m.slots[position].value != 0 {
			t.Fatalf("deleted slot %d retained key/value", position)
		}
		for i := 0; i < 3; i++ {
			got, ok := m.Get(keys[i])
			if ok != (i != removed) || (ok && got != i+1) {
				t.Fatalf("tombstone at position %d broke lookup for key %x", removed, keys[i])
			}
		}
		if removed != 2 {
			if err := m.Set(keys[2], 9); err != nil {
				t.Fatal(err)
			}
			if m.Tombstones() != 1 || m.Capacity() != 4 {
				t.Fatal("overwrite beyond tombstone resized or compacted")
			}
		}
		if err := m.Set(keys[3], 4); err != nil || m.Tombstones() != 0 || m.slots[position].state != occupied {
			t.Fatal("first tombstone was not reused")
		}
	}

	full, err := newWithLimit[int](4, 4)
	if err != nil {
		t.Fatal(err)
	}
	for i := 0; i < 4; i++ {
		if err := full.Set(keys[i], i+1); err != nil {
			t.Fatal(err)
		}
	}
	before := full.Entries()
	if err := full.Set(keys[4], 5); !errors.Is(err, ErrTableFull) || full.Size() != 4 || full.Capacity() != 4 || full.Tombstones() != 0 || !reflect.DeepEqual(full.Entries(), before) {
		t.Fatal("full-table error changed state")
	}
	if err := full.Set(keys[2], 22); err != nil || full.Size() != 4 || full.Capacity() != 4 {
		t.Fatal("overwrite failed at full capacity")
	}
	if !full.Delete(keys[1]) || !full.Has(keys[2]) || full.Tombstones() != 1 {
		t.Fatal("full-table deletion broke probe chain")
	}
	if err := full.Set(keys[4], 5); err != nil || !full.Has(keys[4]) || full.Tombstones() != 0 {
		t.Fatal("tombstone was not reusable after full-table deletion")
	}
	clone := full.Clone()
	if clone.Capacity() != full.Capacity() || clone.Size() != full.Size() || clone.Tombstones() != full.Tombstones() {
		t.Fatal("clone lost physical count state")
	}
	full.Clear()
	if full.Capacity() != 4 || full.Size() != 0 || full.Tombstones() != 0 || clone.Size() != 4 {
		t.Fatal("clear failed to retain capacity or changed clone")
	}
}

func TestOpenAddressingSameCapacityCompactionAndOwnership(t *testing.T) {
	m, err := newWithLimit[int](4, 4)
	if err != nil {
		t.Fatal(err)
	}
	keys := [][]byte{{0}, {4}, {8}}
	for i, key := range keys {
		if err := m.Set(key, i+1); err != nil {
			t.Fatal(err)
		}
	}
	m.Delete(keys[0])
	m.Delete(keys[1])
	if m.Tombstones() != 2 {
		t.Fatal("expected two tombstones before compaction")
	}
	if err := m.Set([]byte{12}, 4); err != nil || m.Capacity() != 4 || m.Tombstones() != 0 || !m.Has(keys[2]) {
		t.Fatal("same-capacity rehash did not clear tombstones")
	}
	key := []byte{0, 255}
	if err := m.Set(key, 7); err != nil {
		t.Fatal(err)
	}
	key[1] = 1
	if !m.Has([]byte{0, 255}) || m.Has(key) {
		t.Fatal("Set did not copy raw input key")
	}
	entries := m.Entries()
	for _, entry := range entries {
		if len(entry.Key) > 0 {
			entry.Key[0] ^= 255
		}
	}
	if !m.Has([]byte{0, 255}) {
		t.Fatal("Entries keys alias internal storage")
	}
	clone := m.Clone()
	clone.Delete([]byte{0, 255})
	if !m.Has([]byte{0, 255}) || clone.Has([]byte{0, 255}) {
		t.Fatal("Clone keys or membership alias original")
	}
	if !bytes.Equal(m.Keys()[0], []byte{0, 255}) {
		t.Fatal("sorted key snapshot changed")
	}
}
