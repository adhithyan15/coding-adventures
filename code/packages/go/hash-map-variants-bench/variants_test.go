package hashmapvariantsbench

import (
	"bytes"
	"fmt"
	"testing"

	adapter "github.com/adhithyan15/coding-adventures/code/packages/go/hash-map"
	oa "github.com/adhithyan15/coding-adventures/code/packages/go/open-addressing-hash-map"
	chain "github.com/adhithyan15/coding-adventures/code/packages/go/separate-chaining-hash-map"
)

type observedEntry struct {
	key   []byte
	value int
}
type observedMap struct {
	name    string
	set     func([]byte, int) error
	get     func([]byte) (int, bool)
	delete  func([]byte) bool
	size    func() int
	keys    func() [][]byte
	entries func() []observedEntry
}

func maps() []observedMap {
	a, c, o := adapter.New[int](), chain.New[int](), oa.New[int]()
	return []observedMap{
		{"adapter", func(k []byte, v int) error { a.Set(k, v); return nil }, a.Get, a.Delete, a.Size, a.Keys, func() []observedEntry {
			out := []observedEntry{}
			for _, e := range a.Entries() {
				out = append(out, observedEntry{e.Key, e.Value})
			}
			return out
		}},
		{"chaining", func(k []byte, v int) error { c.Set(k, v); return nil }, c.Get, c.Delete, c.Size, c.Keys, func() []observedEntry {
			out := []observedEntry{}
			for _, e := range c.Entries() {
				out = append(out, observedEntry{e.Key, e.Value})
			}
			return out
		}},
		{"open-addressing", o.Set, o.Get, o.Delete, o.Size, o.Keys, func() []observedEntry {
			out := []observedEntry{}
			for _, e := range o.Entries() {
				out = append(out, observedEntry{e.Key, e.Value})
			}
			return out
		}},
	}
}
func checkParity(f fixture) error {
	ms := maps()
	check := func(stage string, wantSize int) error {
		for _, m := range ms {
			if m.size() != wantSize {
				return fmt.Errorf("%s %s size %d want %d", stage, m.name, m.size(), wantSize)
			}
			keys, entries := m.keys(), m.entries()
			if len(keys) != wantSize || len(entries) != wantSize {
				return fmt.Errorf("%s %s snapshot size", stage, m.name)
			}
			for i := range entries {
				if !bytes.Equal(keys[i], entries[i].key) {
					return fmt.Errorf("%s %s keys/entries disagree", stage, m.name)
				}
				if i > 0 && bytes.Compare(keys[i-1], keys[i]) >= 0 {
					return fmt.Errorf("%s %s unsorted keys", stage, m.name)
				}
			}
		}
		reference := ms[0].entries()
		for _, m := range ms[1:] {
			got := m.entries()
			for i := range got {
				if !bytes.Equal(got[i].key, reference[i].key) || got[i].value != reference[i].value {
					return fmt.Errorf("%s %s differs from adapter at %d", stage, m.name, i)
				}
			}
		}
		return nil
	}
	seen := map[string]bool{}
	for i, k := range f.keys {
		if len(k) != 16 || seen[string(k)] {
			return fmt.Errorf("duplicate/invalid present key %d", i)
		}
		seen[string(k)] = true
	}
	for i, k := range f.misses {
		if len(k) != 16 || seen[string(k)] {
			return fmt.Errorf("duplicate/invalid miss key %d", i)
		}
		seen[string(k)] = true
	}
	for i, k := range f.keys {
		for _, m := range ms {
			if err := m.set(k, i+1); err != nil {
				return fmt.Errorf("%s insert: %w", m.name, err)
			}
		}
	}
	if err := check("insert", len(f.keys)); err != nil {
		return err
	}
	for i, k := range f.keys {
		for _, m := range ms {
			v, ok := m.get(k)
			if !ok || v != i+1 {
				return fmt.Errorf("%s hit %d", m.name, i)
			}
			_, ok = m.get(f.misses[i])
			if ok {
				return fmt.Errorf("%s false hit %d", m.name, i)
			}
		}
	}
	for i, k := range f.keys {
		for _, m := range ms {
			if err := m.set(k, i+1001); err != nil {
				return fmt.Errorf("%s overwrite: %w", m.name, err)
			}
		}
	}
	if err := check("overwrite", len(f.keys)); err != nil {
		return err
	}
	for i, k := range f.keys {
		for _, m := range ms {
			v, ok := m.get(k)
			if !ok || v != i+1001 {
				return fmt.Errorf("%s overwritten hit %d", m.name, i)
			}
		}
	}
	for i, k := range f.keys {
		for _, m := range ms {
			if !m.delete(k) {
				return fmt.Errorf("%s failed delete %d", m.name, i)
			}
		}
	}
	if err := check("delete", 0); err != nil {
		return err
	}
	for i, k := range f.keys {
		for _, m := range ms {
			if _, ok := m.get(k); ok {
				return fmt.Errorf("%s retained deleted key %d", m.name, i)
			}
		}
	}
	return nil
}
func TestThreeWayParity(t *testing.T) {
	for _, n := range []int{64, 1024} {
		t.Run(fmt.Sprint(n), func(t *testing.T) {
			if err := checkParity(newFixture(n)); err != nil {
				t.Fatal(err)
			}
		})
	}
}
