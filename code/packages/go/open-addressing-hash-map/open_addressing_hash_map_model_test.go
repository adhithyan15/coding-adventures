package openaddressinghashmap

import (
	"bytes"
	"errors"
	"math/rand"
	"sort"
	"testing"
)

// oracleEntries is an association list over raw bytes, independent of the
// package's buckets, hash selection and Keys/Entries implementations.
type oracleEntry struct {
	Key   []byte
	Value int
}

type oracleEntries []oracleEntry

func (o *oracleEntries) set(key []byte, value int) {
	for i := range *o {
		if bytes.Equal((*o)[i].Key, key) {
			(*o)[i].Value = value
			return
		}
	}
	*o = append(*o, oracleEntry{Key: bytes.Clone(key), Value: value})
}

func (o oracleEntries) get(key []byte) (int, bool) {
	for _, entry := range o {
		if bytes.Equal(entry.Key, key) {
			return entry.Value, true
		}
	}
	return 0, false
}

func (o *oracleEntries) delete(key []byte) bool {
	for i := range *o {
		if bytes.Equal((*o)[i].Key, key) {
			*o = append((*o)[:i], (*o)[i+1:]...)
			return true
		}
	}
	return false
}

func (o oracleEntries) sorted() oracleEntries {
	result := append(oracleEntries(nil), o...)
	sort.Slice(result, func(i, j int) bool {
		return bytes.Compare(result[i].Key, result[j].Key) < 0
	})
	return result
}

func assertOpenAddressingHashMapState(t *testing.T, m *OpenAddressingHashMap[int], oracle oracleEntries) {
	t.Helper()
	if m.Size() != len(oracle) {
		t.Fatalf("Size() = %d, want %d", m.Size(), len(oracle))
	}
	for _, key := range [][]byte{nil, {}, []byte("a"), {0, 255}, {255}} {
		want, present := oracle.get(key)
		got, ok := m.Get(key)
		if ok != present || (ok && got != want) || m.Has(key) != present {
			t.Fatalf("key %x: Get=(%d,%v), Has=%v; want (%d,%v)", key, got, ok, m.Has(key), want, present)
		}
	}
	want := oracle.sorted()
	entries := m.Entries()
	keys := m.Keys()
	if len(entries) != len(want) || len(keys) != len(want) {
		t.Fatalf("entries/keys lengths = %d/%d, want %d", len(entries), len(keys), len(want))
	}
	for i, entry := range want {
		if !bytes.Equal(entries[i].Key, entry.Key) || entries[i].Value != entry.Value || !bytes.Equal(keys[i], entry.Key) {
			t.Fatalf("sorted position %d: entry=%x:%d key=%x; want %x:%d", i, entries[i].Key, entries[i].Value, keys[i], entry.Key, entry.Value)
		}
	}
}

// The base-eight digits enumerate each length-L action sequence exactly once.
func TestOpenAddressingHashMapExhaustiveShortHistories(t *testing.T) {
	keys := [][]byte{nil, {}, []byte("a"), {0, 255}}
	states, nonemptyPrefixes := 0, 0
	count := 1
	for length := 0; length <= 5; length++ {
		for ordinal := 0; ordinal < count; ordinal++ {
			m := New[int]()
			var oracle oracleEntries
			rank := ordinal
			if length == 0 {
				assertOpenAddressingHashMapState(t, m, oracle)
			}
			for step := 0; step < length; step++ {
				action := rank % 8
				rank /= 8
				switch action {
				case 0, 1, 2, 3, 4:
					key, value := keys[0], 1
					switch action {
					case 1:
						key, value = keys[1], 2
					case 2:
						key, value = keys[2], 1
					case 3:
						key, value = keys[2], 2
					case 4:
						key, value = keys[3], 3
					}
					if err := m.Set(key, value); err != nil {
						t.Fatalf("length %d ordinal %d step %d: Set error: %v", length, ordinal, step, err)
					}
					oracle.set(key, value)
				case 5, 6:
					key := keys[0]
					if action == 6 {
						key = keys[2]
					}
					if got, want := m.Delete(key), oracle.delete(key); got != want {
						t.Fatalf("length %d ordinal %d step %d: Delete(%x) = %v, want %v", length, ordinal, step, key, got, want)
					}
				case 7:
					m.Clear()
					oracle = nil
				}
				assertOpenAddressingHashMapState(t, m, oracle)
				nonemptyPrefixes++
			}
			states++
		}
		count *= 8
	}
	if states != 37449 || nonemptyPrefixes != 181896 {
		t.Fatalf("enumeration = %d histories/%d prefixes", states, nonemptyPrefixes)
	}
}

func TestOpenAddressingHashMapSeededModelHistories(t *testing.T) {
	rng := rand.New(rand.NewSource(0x18A5E))
	for history := 0; history < 512; history++ {
		data := make([]byte, 64)
		if _, err := rng.Read(data); err != nil {
			t.Fatal(err)
		}
		replayOpenAddressingHashMapBytes(t, data)
	}
}

func TestOpenAddressingHashMapOwnershipAndNilCompatibility(t *testing.T) {
	var zero OpenAddressingHashMap[int]
	if zero.Capacity() != 0 || zero.LoadFactor() != 0 || zero.Clone().Capacity() != 0 {
		t.Fatal("zero value should be uninitialized before first mutation")
	}
	var cleared OpenAddressingHashMap[int]
	cleared.Clear()
	if cleared.Capacity() != DefaultSlotCapacity || cleared.Size() != 0 || cleared.LoadFactor() != 0 {
		t.Fatal("Clear on zero value should initialize default buckets")
	}
	key := []byte{'a', 0, 255}
	if err := zero.Set(key, 7); err != nil {
		t.Fatal(err)
	}
	key[0] = 'z'
	if got, ok := zero.Get([]byte{'a', 0, 255}); !ok || got != 7 || zero.Has(key) {
		t.Fatal("Set did not copy input key bytes")
	}
	if err := zero.Set(nil, 1); err != nil {
		t.Fatal(err)
	}
	if err := zero.Set([]byte{}, 2); err != nil {
		t.Fatal(err)
	}
	if zero.Size() != 2 || !zero.Has(nil) || !zero.Has([]byte{}) {
		t.Fatal("nil and empty keys did not alias")
	}
	keys, entries := zero.Keys(), zero.Entries()
	for _, item := range keys {
		if len(item) > 0 {
			item[0] ^= 255
		}
	}
	for _, item := range entries {
		if len(item.Key) > 0 {
			item.Key[0] ^= 255
		}
	}
	if got, ok := zero.Get([]byte{'a', 0, 255}); !ok || got != 7 {
		t.Fatal("Keys/Entries exposed stored key bytes")
	}
	clone := zero.Clone()
	if err := clone.Set([]byte{'a', 0, 255}, 8); err != nil {
		t.Fatal(err)
	}
	clone.Delete(nil)
	if got, _ := zero.Get([]byte{'a', 0, 255}); got != 7 || !zero.Has(nil) {
		t.Fatal("Clone did not isolate membership/overwrite")
	}
	zero.Clear()
	if zero.Size() != 0 || clone.Size() != 1 {
		t.Fatal("Clear changed clone or retained original entries")
	}
	shared := []int{1}
	pointers := New[*[]int]()
	if err := pointers.Set([]byte("p"), &shared); err != nil {
		t.Fatal(err)
	}
	shallow := pointers.Clone()
	shared[0] = 2
	if value, _ := shallow.Get([]byte("p")); (*value)[0] != 2 {
		t.Fatal("generic value clone unexpectedly deep-copied")
	}

	var absent *OpenAddressingHashMap[int]
	if got, ok := absent.Get(nil); ok || got != 0 || absent.Has(nil) || absent.Size() != 0 || absent.Capacity() != 0 || absent.LoadFactor() != 0 || len(absent.Keys()) != 0 || len(absent.Entries()) != 0 || absent.Clone() == nil {
		t.Fatal("nil-receiver query/Clone compatibility changed")
	}
	if !errors.Is(absent.Set(nil, 1), ErrNilMap) {
		t.Fatal("nil Set should report ErrNilMap")
	}
	absent.Clear()
}
