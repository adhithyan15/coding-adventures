package hashmapvariantsbench

import (
	"bytes"
	"fmt"
	"testing"

	concurrentadapter "github.com/adhithyan15/coding-adventures/code/packages/go/concurrent-hash-map"
	concurrentvariants "github.com/adhithyan15/coding-adventures/code/packages/go/concurrent-hash-map-variants"
)

func sixMaps() []observedMap {
	ms := maps()
	a := concurrentadapter.New[int]()
	c := concurrentvariants.NewConcurrentSeparateChainingHashMap[int]()
	o := concurrentvariants.NewConcurrentOpenAddressingHashMap[int]()
	ms = append(ms,
		observedMap{"concurrent-adapter", func(k []byte, v int) error { a.Set(k, v); return nil }, a.Get, a.Delete, a.Size, a.Keys, func() []observedEntry {
			out := []observedEntry{}
			for _, e := range a.Entries() {
				out = append(out, observedEntry{e.Key, e.Value})
			}
			return out
		}},
		observedMap{"concurrent-chaining", func(k []byte, v int) error { c.Set(k, v); return nil }, c.Get, c.Delete, c.Size, c.Keys, func() []observedEntry {
			out := []observedEntry{}
			for _, e := range c.Entries() {
				out = append(out, observedEntry{e.Key, e.Value})
			}
			return out
		}},
		observedMap{"concurrent-open-addressing", o.Set, o.Get, o.Delete, o.Size, o.Keys, func() []observedEntry {
			out := []observedEntry{}
			for _, e := range o.Entries() {
				out = append(out, observedEntry{e.Key, e.Value})
			}
			return out
		}},
	)
	return ms
}
func checkSixWayParity(f fixture) error {
	ms := sixMaps()
	check := func(stage string, wantSize int) error {
		reference := ms[0].entries()
		if len(reference) != wantSize {
			return fmt.Errorf("%s adapter size %d want %d", stage, len(reference), wantSize)
		}
		for _, m := range ms {
			if m.size() != wantSize {
				return fmt.Errorf("%s %s size %d", stage, m.name, m.size())
			}
			keys, entries := m.keys(), m.entries()
			if len(keys) != wantSize || len(entries) != wantSize {
				return fmt.Errorf("%s %s snapshot length", stage, m.name)
			}
			for i := range entries {
				if !bytes.Equal(keys[i], entries[i].key) || !bytes.Equal(entries[i].key, reference[i].key) || entries[i].value != reference[i].value {
					return fmt.Errorf("%s %s entry %d", stage, m.name, i)
				}
				if i > 0 && bytes.Compare(keys[i-1], keys[i]) >= 0 {
					return fmt.Errorf("%s %s unsorted keys", stage, m.name)
				}
			}
		}
		return nil
	}
	for j, k := range f.keys {
		for _, m := range ms {
			if err := m.set(k, j+1); err != nil {
				return fmt.Errorf("%s insert: %w", m.name, err)
			}
		}
	}
	if err := check("insert", len(f.keys)); err != nil {
		return err
	}
	for j, k := range f.keys {
		for _, m := range ms {
			value, ok := m.get(k)
			if !ok || value != j+1 {
				return fmt.Errorf("%s hit %d", m.name, j)
			}
			if _, ok := m.get(f.misses[j]); ok {
				return fmt.Errorf("%s false hit %d", m.name, j)
			}
		}
	}
	for j, k := range f.keys {
		for _, m := range ms {
			if err := m.set(k, j+1001); err != nil {
				return fmt.Errorf("%s overwrite: %w", m.name, err)
			}
		}
	}
	if err := check("overwrite", len(f.keys)); err != nil {
		return err
	}
	for j, k := range f.keys {
		for _, m := range ms {
			value, ok := m.get(k)
			if !ok || value != j+1001 {
				return fmt.Errorf("%s overwritten hit %d", m.name, j)
			}
		}
	}
	for j, k := range f.keys {
		for _, m := range ms {
			if !m.delete(k) {
				return fmt.Errorf("%s failed delete %d", m.name, j)
			}
		}
	}
	if err := check("delete", 0); err != nil {
		return err
	}
	for j, k := range f.keys {
		for _, m := range ms {
			if _, ok := m.get(k); ok {
				return fmt.Errorf("%s retained deleted key %d", m.name, j)
			}
		}
	}
	return nil
}
func TestSixWayParity(t *testing.T) {
	for _, n := range []int{64, 1024} {
		t.Run(fmt.Sprint(n), func(t *testing.T) {
			if err := checkSixWayParity(newFixture(n)); err != nil {
				t.Fatal(err)
			}
		})
	}
}
