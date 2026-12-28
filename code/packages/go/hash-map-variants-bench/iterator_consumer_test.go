package hashmapvariantsbench

import (
	"bytes"
	"fmt"
	"sort"
	"testing"

	adapter "github.com/adhithyan15/coding-adventures/code/packages/go/hash-map"
	oa "github.com/adhithyan15/coding-adventures/code/packages/go/open-addressing-hash-map"
	chain "github.com/adhithyan15/coding-adventures/code/packages/go/separate-chaining-hash-map"
)

type oracleRow struct {
	key   []byte
	value int
}
type cursorAPI struct {
	name    string
	set     func([]byte, int) error
	delete  func([]byte) bool
	entries func() []oracleRow
	capture func() func() (oracleRow, bool)
}

func cursorAPIs() []cursorAPI {
	a, c, o := adapter.New[int](), chain.New[int](), oa.New[int]()
	return []cursorAPI{
		{"adapter", func(k []byte, v int) error { a.Set(k, v); return nil }, a.Delete, func() []oracleRow {
			out := []oracleRow{}
			for _, e := range a.Entries() {
				out = append(out, oracleRow{e.Key, e.Value})
			}
			return out
		}, func() func() (oracleRow, bool) {
			it := a.Iterator()
			return func() (oracleRow, bool) { e, ok := it.Next(); return oracleRow{e.Key, e.Value}, ok }
		}},
		{"chaining", func(k []byte, v int) error { c.Set(k, v); return nil }, c.Delete, func() []oracleRow {
			out := []oracleRow{}
			for _, e := range c.Entries() {
				out = append(out, oracleRow{e.Key, e.Value})
			}
			return out
		}, func() func() (oracleRow, bool) {
			it := c.Iterator()
			return func() (oracleRow, bool) { e, ok := it.Next(); return oracleRow{e.Key, e.Value}, ok }
		}},
		{"open-addressing", o.Set, o.Delete, func() []oracleRow {
			out := []oracleRow{}
			for _, e := range o.Entries() {
				out = append(out, oracleRow{e.Key, e.Value})
			}
			return out
		}, func() func() (oracleRow, bool) {
			it := o.Iterator()
			return func() (oracleRow, bool) { e, ok := it.Next(); return oracleRow{e.Key, e.Value}, ok }
		}},
	}
}
func oracleSet(rows []oracleRow, key []byte, value int) []oracleRow {
	for i := range rows {
		if bytes.Equal(rows[i].key, key) {
			rows[i] = oracleRow{bytes.Clone(key), value}
			return rows
		}
	}
	return append(rows, oracleRow{bytes.Clone(key), value})
}
func oracleDelete(rows []oracleRow, key []byte) ([]oracleRow, bool) {
	for i := range rows {
		if bytes.Equal(rows[i].key, key) {
			return append(rows[:i:i], rows[i+1:]...), true
		}
	}
	return rows, false
}
func oracleSnapshot(rows []oracleRow) []oracleRow {
	out := make([]oracleRow, len(rows))
	for i, r := range rows {
		out[i] = oracleRow{bytes.Clone(r.key), r.value}
	}
	sort.Slice(out, func(i, j int) bool { return bytes.Compare(out[i].key, out[j].key) < 0 })
	return out
}
func equalRows(got, want []oracleRow) bool {
	if len(got) != len(want) {
		return false
	}
	for i := range got {
		if !bytes.Equal(got[i].key, want[i].key) || got[i].value != want[i].value {
			return false
		}
	}
	return true
}

type cursorState struct {
	name  string
	next  func() (oracleRow, bool)
	want  []oracleRow
	index int
}

func runCursorHistory(data []byte) error {
	apis := cursorAPIs()
	rows := []oracleRow{}
	cursors := []cursorState{}
	advance := func() error {
		for i := range cursors {
			cursor := &cursors[i]
			got, ok := cursor.next()
			wantOK := cursor.index < len(cursor.want)
			if ok != wantOK {
				return fmt.Errorf("%s cursor presence at %d", cursor.name, cursor.index)
			}
			if ok {
				want := cursor.want[cursor.index]
				if !bytes.Equal(got.key, want.key) || got.value != want.value {
					return fmt.Errorf("%s cursor value at %d", cursor.name, cursor.index)
				}
				cursor.index++
				if len(got.key) > 0 {
					got.key[0] ^= 0xff
				}
			}
		}
		return nil
	}
	keys := [][]byte{nil, {0}}
	for step, word := range data {
		switch word % 6 {
		case 0, 1:
			key := keys[int(word%2)]
			rows = oracleSet(rows, key, step+1)
			for _, api := range apis {
				if err := api.set(key, step+1); err != nil {
					return fmt.Errorf("%s set: %w", api.name, err)
				}
			}
		case 2, 3:
			key := keys[int(word%2)]
			var expected bool
			rows, expected = oracleDelete(rows, key)
			for _, api := range apis {
				if api.delete(key) != expected {
					return fmt.Errorf("%s delete at %d", api.name, step)
				}
			}
		case 4:
			expected := oracleSnapshot(rows)
			for _, api := range apis {
				cursors = append(cursors, cursorState{api.name, api.capture(), expected, 0})
			}
		case 5:
			if err := advance(); err != nil {
				return err
			}
		}
		expected := oracleSnapshot(rows)
		for _, api := range apis {
			if !equalRows(api.entries(), expected) {
				return fmt.Errorf("%s current state after %d", api.name, step)
			}
		}
	}
	for range data {
		if err := advance(); err != nil {
			return err
		}
	}
	for _, cursor := range cursors {
		if cursor.index != len(cursor.want) {
			return fmt.Errorf("%s snapshot not drained", cursor.name)
		}
	}
	if err := advance(); err != nil {
		return err
	}
	return nil
}
func TestIteratorExhaustiveShortHistories(t *testing.T) {
	const actions = 6
	const steps = 5
	const histories = actions * actions * actions * actions * actions
	for mask := 0; mask < histories; mask++ {
		n := mask
		history := make([]byte, steps)
		for i := range history {
			history[i] = byte(n % actions)
			n /= actions
		}
		if err := runCursorHistory(history); err != nil {
			t.Fatalf("history %v: %v", history, err)
		}
	}
}
func TestIteratorSeededHistories(t *testing.T) {
	var state uint64 = 0xC0FFEE
	for sample := 0; sample < 256; sample++ {
		history := make([]byte, 32)
		for i := range history {
			state ^= state << 13
			state ^= state >> 7
			state ^= state << 17
			history[i] = byte(state)
		}
		if err := runCursorHistory(history); err != nil {
			t.Fatalf("sample %d: %v", sample, err)
		}
	}
}
func FuzzIteratorStateModel(f *testing.F) {
	f.Add([]byte{})
	f.Add([]byte{4, 0, 4, 1, 5, 3, 5, 5})
	f.Add([]byte{0, 1, 4, 5, 2, 3, 5})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 64 {
			data = data[:64]
		}
		if err := runCursorHistory(data); err != nil {
			t.Fatal(err)
		}
	})
}
