package concurrenthashmapvariants

import (
	"bytes"
	"encoding/hex"
	"errors"
	"fmt"
	"sort"
	"sync"
	"sync/atomic"
	"testing"

	oa "github.com/adhithyan15/coding-adventures/code/packages/go/open-addressing-hash-map"
	chain "github.com/adhithyan15/coding-adventures/code/packages/go/separate-chaining-hash-map"
)

type variantAPI struct {
	name         string
	set          func([]byte, int) error
	get          func([]byte) (int, bool)
	has          func([]byte) bool
	delete       func([]byte) bool
	size         func() int
	capacity     func() int
	clear        func()
	entries      func() []Entry[int]
	iterator     func() *Iterator[int]
	cloneEntries func() []Entry[int]
}

func variants() []variantAPI {
	c, o := NewConcurrentSeparateChainingHashMap[int](), NewConcurrentOpenAddressingHashMap[int]()
	return []variantAPI{
		{"chaining", func(k []byte, v int) error { c.Set(k, v); return nil }, c.Get, c.Has, c.Delete, c.Size, c.Capacity, c.Clear, c.Entries, c.Iterator, func() []Entry[int] { return c.Clone().Entries() }},
		{"open-addressing", o.Set, o.Get, o.Has, o.Delete, o.Size, o.Capacity, o.Clear, o.Entries, o.Iterator, func() []Entry[int] { return o.Clone().Entries() }},
	}
}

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
func entriesString(entries []Entry[int]) string {
	out := ""
	for _, e := range entries {
		out += fmt.Sprintf("%s=%d;", hex.EncodeToString(e.Key), e.Value)
	}
	return out
}
func runActual(v variantAPI, op int) string {
	keys := [][]byte{nil, {0}}
	key := keys[op%2]
	switch op {
	case 0, 1:
		if err := v.set(key, op+10); err != nil {
			return "set-error:" + err.Error()
		}
		return "set"
	case 2, 3:
		return fmt.Sprintf("delete:%t", v.delete(key))
	case 4, 5:
		value, ok := v.get(key)
		return fmt.Sprintf("get:%t:%d", ok, value)
	case 6:
		return fmt.Sprintf("size:%d", v.size())
	case 7:
		return "entries:" + entriesString(v.entries())
	case 8:
		it := v.iterator()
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
	panic("invalid op")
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
		value, ok := modelGet(rows, key)
		return rows, fmt.Sprintf("get:%t:%d", ok, value)
	case 6:
		return rows, fmt.Sprintf("size:%d", len(rows))
	case 7:
		return rows, "entries:" + modelString(rows)
	case 8:
		return rows, "iterator:" + modelString(rows)
	}
	panic("invalid op")
}
func TestTwoOperationConcurrentHistories(t *testing.T) {
	for _, factory := range []struct {
		name string
		new  func() variantAPI
	}{
		{"chaining", func() variantAPI { return variants()[0] }},
		{"open-addressing", func() variantAPI { return variants()[1] }},
	} {
		t.Run(factory.name, func(t *testing.T) {
			for initial := 0; initial < 4; initial++ {
				for left := 0; left < 9; left++ {
					for right := 0; right < 9; right++ {
						v := factory.new()
						rows := []modelRow{}
						if initial&1 != 0 {
							if err := v.set(nil, 21); err != nil {
								t.Fatal(err)
							}
							rows = modelSet(rows, nil, 21)
						}
						if initial&2 != 0 {
							if err := v.set([]byte{0}, 22); err != nil {
								t.Fatal(err)
							}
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
								outputs[i] = runActual(v, ops[i])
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
							if want == outputs && modelString(state) == entriesString(v.entries()) {
								matched = true
								break
							}
						}
						if !matched {
							t.Fatalf("initial=%d pair=%v outputs=%v stamps=%v/%v final=%s", initial, ops, outputs, starts, ends, entriesString(v.entries()))
						}
					}
				}
			}
		})
	}
}
func TestBackendPoliciesAndOwnership(t *testing.T) {
	var nilC *ConcurrentSeparateChainingHashMap[*int]
	var nilO *ConcurrentOpenAddressingHashMap[*int]
	if nilC.Size() != 0 || nilO.Size() != 0 || nilC.Capacity() != 0 || nilO.Capacity() != 0 || nilC.LoadFactor() != 0 || nilO.LoadFactor() != 0 || nilO.Tombstones() != 0 {
		t.Fatal("nil reads")
	}
	if nilC.Has(nil) || nilO.Has(nil) || nilC.Delete(nil) || nilO.Delete(nil) || len(nilC.Keys()) != 0 || len(nilO.Keys()) != 0 || len(nilC.Entries()) != 0 || len(nilO.Entries()) != 0 {
		t.Fatal("nil query/snapshot")
	}
	if value, ok := nilC.Get(nil); ok || value != nil {
		t.Fatal("nil chaining Get")
	}
	if value, ok := nilO.Get(nil); ok || value != nil {
		t.Fatal("nil OA Get")
	}
	if _, ok := nilC.Iterator().Next(); ok {
		t.Fatal("nil chaining iterator")
	}
	if _, ok := nilO.Iterator().Next(); ok {
		t.Fatal("nil OA iterator")
	}
	if nilC.Clone().Size() != 0 || nilO.Clone().Size() != 0 {
		t.Fatal("nil clone")
	}
	if !errors.Is(nilO.Set(nil, nil), oa.ErrNilMap) {
		t.Fatal("nil OA Set")
	}
	nilO.Clear()
	func() {
		defer func() {
			if recover() == nil {
				t.Error("nil chaining Set must panic")
			}
		}()
		nilC.Set(nil, nil)
	}()
	func() {
		defer func() {
			if recover() == nil {
				t.Error("nil chaining Clear must panic")
			}
		}()
		nilC.Clear()
	}()
	if _, err := NewConcurrentSeparateChainingHashMapWithCapacity[int](0); !errors.Is(err, chain.ErrInvalidCapacity) {
		t.Fatal("chain capacity error")
	}
	if _, err := NewConcurrentOpenAddressingHashMapWithCapacity[int](0); !errors.Is(err, oa.ErrInvalidCapacity) {
		t.Fatal("OA capacity error")
	}
	c, err := NewConcurrentSeparateChainingHashMapWithCapacity[*int](2)
	if err != nil {
		t.Fatal(err)
	}
	o, err := NewConcurrentOpenAddressingHashMapWithCapacity[*int](2)
	if err != nil {
		t.Fatal(err)
	}
	value := 7
	key := []byte{1, 0xff}
	c.Set(key, &value)
	if err := o.Set(key, &value); err != nil {
		t.Fatal(err)
	}
	key[0] = 9
	for _, entry := range []struct {
		name         string
		get          func([]byte) (*int, bool)
		keys         func() [][]byte
		entries      func() []Entry[*int]
		iterator     func() *Iterator[*int]
		clear        func()
		cloneEntries func() []Entry[*int]
	}{
		{"chaining", c.Get, c.Keys, c.Entries, c.Iterator, c.Clear, func() []Entry[*int] { return c.Clone().Entries() }},
		{"open-addressing", o.Get, o.Keys, o.Entries, o.Iterator, o.Clear, func() []Entry[*int] { return o.Clone().Entries() }},
	} {
		if got, ok := entry.get([]byte{1, 0xff}); !ok || got != &value {
			t.Fatalf("%s Set key ownership", entry.name)
		}
		snapshot := entry.entries()
		keys := entry.keys()
		cursor := entry.iterator()
		clone := entry.cloneEntries()
		snapshot[0].Key[0] = 2
		keys[0][0] = 4
		if got, ok := entry.get([]byte{1, 0xff}); !ok || got != &value {
			t.Fatalf("%s returned key alias", entry.name)
		}
		next, ok := cursor.Next()
		if !ok || !bytes.Equal(next.Key, []byte{1, 0xff}) {
			t.Fatalf("%s cursor key", entry.name)
		}
		next.Key[0] = 3
		entry.clear()
		value = 8
		if len(clone) != 1 || !bytes.Equal(clone[0].Key, []byte{1, 0xff}) || clone[0].Value != &value || *snapshot[0].Value != 8 || *next.Value != 8 {
			t.Fatalf("%s shallow/clone ownership", entry.name)
		}
		if _, ok := cursor.Next(); ok {
			t.Fatalf("%s exhausted cursor", entry.name)
		}
	}
	var zeroC ConcurrentSeparateChainingHashMap[int]
	var zeroO ConcurrentOpenAddressingHashMap[int]
	if zeroC.Capacity() != 0 || zeroO.Capacity() != 0 {
		t.Fatal("zero capacity before mutation")
	}
	zeroC.Clear()
	zeroO.Clear()
	if zeroC.Capacity() != chain.DefaultBucketCapacity || zeroO.Capacity() != oa.DefaultSlotCapacity {
		t.Fatal("zero Clear capacity")
	}
	var setC ConcurrentSeparateChainingHashMap[int]
	var setO ConcurrentOpenAddressingHashMap[int]
	setC.Set([]byte{1}, 1)
	if err := setO.Set([]byte{1}, 1); err != nil {
		t.Fatal(err)
	}
	if setC.Capacity() != chain.DefaultBucketCapacity || setO.Capacity() != oa.DefaultSlotCapacity {
		t.Fatal("zero Set capacity")
	}
}
func TestHandshakedSnapshots(t *testing.T) {
	for _, v := range variants() {
		t.Run(v.name, func(t *testing.T) {
			inserted := make(chan struct{})
			captured := make(chan struct{})
			mutated := make(chan struct{})
			var wg sync.WaitGroup
			wg.Add(2)
			go func() {
				defer wg.Done()
				if err := v.set([]byte{0x41}, 1); err != nil {
					t.Error(err)
				}
				close(inserted)
				<-captured
				if err := v.set([]byte{0x41}, 2); err != nil {
					t.Error(err)
				}
				v.clear()
				close(mutated)
			}()
			go func() {
				defer wg.Done()
				<-inserted
				it := v.iterator()
				close(captured)
				<-mutated
				e, ok := it.Next()
				if !ok || !bytes.Equal(e.Key, []byte{0x41}) || e.Value != 1 {
					t.Error("captured snapshot changed")
				}
				if _, ok := it.Next(); ok {
					t.Error("snapshot grew")
				}
				if v.size() != 0 {
					t.Error("clear not visible")
				}
			}()
			wg.Wait()
		})
	}
}
func TestConcurrentReadersWriters(t *testing.T) {
	for _, v := range variants() {
		t.Run(v.name, func(t *testing.T) {
			start := make(chan struct{})
			var wg sync.WaitGroup
			for worker := 0; worker < 4; worker++ {
				wg.Add(1)
				go func(worker int) {
					defer wg.Done()
					<-start
					for i := 0; i < 100; i++ {
						key := []byte{byte(worker), byte(i)}
						if err := v.set(key, i); err != nil {
							t.Error(err)
							return
						}
						if i%2 == 0 {
							v.delete(key)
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
						entries := v.entries()
						for j := 1; j < len(entries); j++ {
							if bytes.Compare(entries[j-1].Key, entries[j].Key) >= 0 {
								t.Error("unsorted snapshot")
								return
							}
						}
						it := v.iterator()
						var prev []byte
						first := true
						for {
							e, ok := it.Next()
							if !ok {
								break
							}
							if !first && bytes.Compare(prev, e.Key) >= 0 {
								t.Error("unsorted cursor")
								return
							}
							prev = e.Key
							first = false
						}
					}
				}()
			}
			close(start)
			wg.Wait()
			if v.size() != 200 {
				t.Fatalf("final size %d", v.size())
			}
			for worker := 0; worker < 4; worker++ {
				for i := 0; i < 100; i++ {
					_, ok := v.get([]byte{byte(worker), byte(i)})
					if ok != (i%2 == 1) {
						t.Fatal("final key mismatch")
					}
				}
			}
		})
	}
}
func FuzzConcurrentVariantsHistory(f *testing.F) {
	f.Add([]byte{})
	f.Add([]byte{0, 1, 7, 4, 2, 8})
	f.Add([]byte{1, 3, 5, 6})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 64 {
			data = data[:64]
		}
		for _, v := range variants() {
			rows := []modelRow{}
			for i, b := range data {
				op := int(b) % 9
				var want string
				rows, want = runModel(rows, op)
				if got := runActual(v, op); got != want {
					t.Fatalf("%s step %d: %s != %s", v.name, i, got, want)
				}
				if entriesString(v.entries()) != modelString(rows) {
					t.Fatalf("%s state at %d", v.name, i)
				}
			}
		}
	})
}
