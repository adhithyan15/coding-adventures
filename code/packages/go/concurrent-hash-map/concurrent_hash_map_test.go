package concurrenthashmap

import (
	"bytes"
	"encoding/hex"
	"fmt"
	"sort"
	"sync"
	"sync/atomic"
	"testing"
)

type modelRow struct {
	key   []byte
	value int
}

func modelSet(rows []modelRow, key []byte, value int) []modelRow {
	for i := range rows {
		if bytes.Equal(rows[i].key, key) {
			rows[i] = modelRow{bytes.Clone(key), value}
			return rows
		}
	}
	return append(rows, modelRow{bytes.Clone(key), value})
}
func modelDelete(rows []modelRow, key []byte) ([]modelRow, bool) {
	for i := range rows {
		if bytes.Equal(rows[i].key, key) {
			return append(rows[:i:i], rows[i+1:]...), true
		}
	}
	return rows, false
}
func modelGet(rows []modelRow, key []byte) (int, bool) {
	for _, r := range rows {
		if bytes.Equal(r.key, key) {
			return r.value, true
		}
	}
	return 0, false
}
func modelString(rows []modelRow) string {
	copyRows := append([]modelRow(nil), rows...)
	sort.Slice(copyRows, func(i, j int) bool { return bytes.Compare(copyRows[i].key, copyRows[j].key) < 0 })
	out := ""
	for _, r := range copyRows {
		out += fmt.Sprintf("%s=%d;", hex.EncodeToString(r.key), r.value)
	}
	return out
}
func mapString(m *ConcurrentHashMap[int]) string {
	out := ""
	for _, e := range m.Entries() {
		out += fmt.Sprintf("%s=%d;", hex.EncodeToString(e.Key), e.Value)
	}
	return out
}
func runActual(m *ConcurrentHashMap[int], op int) string {
	keys := [][]byte{nil, {0}}
	key := keys[op%2]
	switch op {
	case 0, 1:
		m.Set(key, op+10)
		return "set"
	case 2, 3:
		return fmt.Sprintf("delete:%t", m.Delete(key))
	case 4, 5:
		v, ok := m.Get(key)
		return fmt.Sprintf("get:%t:%d", ok, v)
	case 6:
		return fmt.Sprintf("size:%d", m.Size())
	case 7:
		return "entries:" + mapString(m)
	case 8:
		it := m.Iterator()
		out := ""
		for {
			e, ok := it.Next()
			if !ok {
				break
			}
			out += fmt.Sprintf("%s=%d;", hex.EncodeToString(e.Key), e.Value)
		}
		return "iterator:" + out
	}
	panic("invalid operation")
}
func runModel(rows []modelRow, op int) ([]modelRow, string) {
	keys := [][]byte{nil, {0}}
	key := keys[op%2]
	switch op {
	case 0, 1:
		return modelSet(rows, key, op+10), "set"
	case 2, 3:
		next, ok := modelDelete(rows, key)
		return next, fmt.Sprintf("delete:%t", ok)
	case 4, 5:
		v, ok := modelGet(rows, key)
		return rows, fmt.Sprintf("get:%t:%d", ok, v)
	case 6:
		return rows, fmt.Sprintf("size:%d", len(rows))
	case 7:
		return rows, "entries:" + modelString(rows)
	case 8:
		return rows, "iterator:" + modelString(rows)
	}
	panic("invalid operation")
}
func TestConcurrentTwoOperationHistories(t *testing.T) {
	for initial := 0; initial < 4; initial++ {
		for left := 0; left < 9; left++ {
			for right := 0; right < 9; right++ {
				m := New[int]()
				rows := []modelRow{}
				if initial&1 != 0 {
					m.Set(nil, 21)
					rows = modelSet(rows, nil, 21)
				}
				if initial&2 != 0 {
					m.Set([]byte{0}, 22)
					rows = modelSet(rows, []byte{0}, 22)
				}
				ops := [2]int{left, right}
				var outputs [2]string
				var starts, ends [2]int64
				var order atomic.Int64
				start := make(chan struct{})
				var wg sync.WaitGroup
				for i := 0; i < 2; i++ {
					wg.Add(1)
					go func(i int) {
						defer wg.Done()
						<-start
						starts[i] = order.Add(1)
						outputs[i] = runActual(m, ops[i])
						ends[i] = order.Add(1)
					}(i)
				}
				close(start)
				wg.Wait()
				matched := false
				for _, sequence := range [][2]int{{0, 1}, {1, 0}} {
					if ends[sequence[1]] < starts[sequence[0]] {
						continue
					}
					state := append([]modelRow(nil), rows...)
					var want [2]string
					for _, i := range sequence {
						state, want[i] = runModel(state, ops[i])
					}
					if want == outputs && modelString(state) == mapString(m) {
						matched = true
						break
					}
				}
				if !matched {
					t.Fatalf("nonlinearizable pair initial=%d ops=%v outputs=%v stamps=%v/%v final=%s", initial, ops, outputs, starts, ends, mapString(m))
				}
			}
		}
	}
}
func TestConcurrentOwnershipNilAndClone(t *testing.T) {
	var nilMap *ConcurrentHashMap[*int]
	if nilMap.Size() != 0 || nilMap.Has(nil) || nilMap.Delete(nil) {
		t.Fatal("nil queries")
	}
	if _, ok := nilMap.Get(nil); ok {
		t.Fatal("nil get")
	}
	if _, ok := nilMap.Iterator().Next(); ok {
		t.Fatal("nil iterator")
	}
	if nilMap.Clone().Size() != 0 {
		t.Fatal("nil clone")
	}
	for _, write := range []func(){func() { nilMap.Set(nil, nil) }, func() { nilMap.Clear() }} {
		func() {
			defer func() {
				if recover() == nil {
					t.Error("nil write did not panic")
				}
			}()
			write()
		}()
	}
	var zero ConcurrentHashMap[*int]
	if zero.Size() != 0 || len(zero.Entries()) != 0 {
		t.Fatal("zero map")
	}
	value := 7
	key := []byte{0xff, 0}
	zero.Set(key, &value)
	key[0] = 0
	if !zero.Has([]byte{0xff, 0}) || zero.Has(key) {
		t.Fatal("input key not copied")
	}
	entries := zero.Entries()
	entries[0].Key[0] = 1
	keys := zero.Keys()
	keys[0][0] = 2
	cursor := zero.Iterator()
	snapshot, ok := cursor.Next()
	if !ok || !bytes.Equal(snapshot.Key, []byte{0xff, 0}) {
		t.Fatal("snapshot")
	}
	snapshot.Key[0] = 3
	clone := zero.Clone()
	zero.Clear()
	value = 8
	if clone.Size() != 1 || !clone.Has([]byte{0xff, 0}) {
		t.Fatal("clone not detached")
	}
	if _, ok := cursor.Next(); ok {
		t.Fatal("cursor exhaustion")
	}
	if *clone.Entries()[0].Value != 8 {
		t.Fatal("value should remain shallow")
	}
}
func TestConcurrentReadersAndWriters(t *testing.T) {
	m := New[int]()
	start := make(chan struct{})
	var wg sync.WaitGroup
	for worker := 0; worker < 4; worker++ {
		wg.Add(1)
		go func(worker int) {
			defer wg.Done()
			<-start
			for i := 0; i < 100; i++ {
				key := []byte{byte(worker), byte(i)}
				m.Set(key, i)
				if i%2 == 0 {
					m.Delete(key)
				}
			}
		}(worker)
	}
	for reader := 0; reader < 4; reader++ {
		wg.Add(1)
		go func() {
			defer wg.Done()
			<-start
			for i := 0; i < 200; i++ {
				keys := m.Keys()
				for j := 1; j < len(keys); j++ {
					if bytes.Compare(keys[j-1], keys[j]) >= 0 {
						t.Error("unsorted keys")
						return
					}
				}
				entries := m.Entries()
				for j := 1; j < len(entries); j++ {
					if bytes.Compare(entries[j-1].Key, entries[j].Key) >= 0 {
						t.Error("unsorted entries")
						return
					}
				}
				it := m.Iterator()
				var previous []byte
				first := true
				for {
					e, ok := it.Next()
					if !ok {
						break
					}
					if !first && bytes.Compare(previous, e.Key) >= 0 {
						t.Error("unsorted cursor")
						return
					}
					previous = e.Key
					first = false
				}
			}
		}()
	}
	close(start)
	wg.Wait()
	if m.Size() != 200 {
		t.Fatalf("final size %d", m.Size())
	}
	for worker := 0; worker < 4; worker++ {
		for i := 0; i < 100; i++ {
			_, ok := m.Get([]byte{byte(worker), byte(i)})
			if ok != (i%2 == 1) {
				t.Fatal("final key mismatch")
			}
		}
	}
}
func FuzzConcurrentMapHistory(f *testing.F) {
	f.Add([]byte{})
	f.Add([]byte{0, 1, 7, 4, 2, 8})
	f.Add([]byte{1, 3, 5, 6})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 64 {
			data = data[:64]
		}
		m := New[int]()
		rows := []modelRow{}
		for i, b := range data {
			op := int(b) % 9
			var want string
			rows, want = runModel(rows, op)
			if got := runActual(m, op); got != want {
				t.Fatalf("step %d op %d: %s != %s", i, op, got, want)
			}
			if mapString(m) != modelString(rows) {
				t.Fatalf("state at step %d", i)
			}
		}
	})
}

func TestConcurrentHandshakedSnapshot(t *testing.T) {
	m := New[int]()
	inserted := make(chan struct{})
	captured := make(chan struct{})
	mutated := make(chan struct{})
	var wg sync.WaitGroup
	wg.Add(2)
	go func() {
		defer wg.Done()
		m.Set([]byte{0x41}, 1)
		close(inserted)
		<-captured
		m.Set([]byte{0x41}, 2)
		m.Set([]byte{0x42}, 3)
		m.Clear()
		close(mutated)
	}()
	go func() {
		defer wg.Done()
		<-inserted
		it := m.Iterator()
		close(captured)
		<-mutated
		entry, ok := it.Next()
		if !ok || !bytes.Equal(entry.Key, []byte{0x41}) || entry.Value != 1 {
			t.Error("captured snapshot changed")
		}
		if _, ok := it.Next(); ok {
			t.Error("snapshot grew after capture")
		}
		if m.Size() != 0 {
			t.Error("clear not visible after handshake")
		}
	}()
	wg.Wait()
}
