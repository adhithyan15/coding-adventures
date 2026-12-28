package hashmapvariantsbench

import (
	"bytes"
	"testing"

	concurrent "github.com/adhithyan15/coding-adventures/code/packages/go/concurrent-hash-map"
)

func TestOwnershipAuditExternalParity(t *testing.T) {
	c := concurrent.New[int]()
	maps := append(maps(), observedMap{
		name: "concurrent", set: func(k []byte, v int) error { c.Set(k, v); return nil }, get: c.Get, delete: c.Delete, size: c.Size, keys: c.Keys,
		entries: func() []observedEntry {
			out := []observedEntry{}
			for _, e := range c.Entries() {
				out = append(out, observedEntry{e.Key, e.Value})
			}
			return out
		},
	})
	for _, m := range maps {
		key := []byte{0, 0xff}
		if err := m.set(key, 1); err != nil {
			t.Fatal(err)
		}
		key[0] = 9
		if got, ok := m.get([]byte{0, 0xff}); !ok || got != 1 {
			t.Fatalf("%s lost copied input key", m.name)
		}
		if _, ok := m.get(key); ok {
			t.Fatalf("%s retained caller alias", m.name)
		}
		overwrite := []byte{0, 0xff}
		if err := m.set(overwrite, 4); err != nil {
			t.Fatal(err)
		}
		overwrite[0] = 7
		if got, ok := m.get([]byte{0, 0xff}); !ok || got != 4 {
			t.Fatalf("%s overwrite lost original key", m.name)
		}
		if _, ok := m.get(overwrite); ok {
			t.Fatalf("%s retained overwrite input alias", m.name)
		}
		if err := m.set(nil, 2); err != nil {
			t.Fatal(err)
		}
		if err := m.set([]byte{}, 3); err != nil {
			t.Fatal(err)
		}
		if m.size() != 2 {
			t.Fatalf("%s nil/empty identity", m.name)
		}
		if got, ok := m.get(nil); !ok || got != 3 {
			t.Fatalf("%s empty lookup", m.name)
		}
		entries := m.entries()
		keys := m.keys()
		if len(entries) != 2 || len(keys) != 2 || len(entries[0].key) != 0 || !bytes.Equal(entries[1].key, []byte{0, 0xff}) || !bytes.Equal(keys[1], []byte{0, 0xff}) {
			t.Fatalf("%s sorted snapshot", m.name)
		}
		entries[1].key[0] = 5
		keys[1][0] = 6
		if got, ok := m.get([]byte{0, 0xff}); !ok || got != 4 {
			t.Fatalf("%s returned-key alias", m.name)
		}
	}
}
