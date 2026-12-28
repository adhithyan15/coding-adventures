package hashmapvariantsbench

import (
	"bytes"
	"sync"
	"testing"

	variants "github.com/adhithyan15/coding-adventures/code/packages/go/concurrent-hash-map-variants"
	adapter "github.com/adhithyan15/coding-adventures/code/packages/go/hash-map"
)

func TestConcurrentBackendVariantsExternalConsumer(t *testing.T) {
	c := variants.NewConcurrentSeparateChainingHashMap[int]()
	o := variants.NewConcurrentOpenAddressingHashMap[int]()
	for _, backend := range []struct {
		name     string
		set      func([]byte, int) error
		delete   func([]byte) bool
		size     func() int
		entries  func() []variants.Entry[int]
		iterator func() *variants.Iterator[int]
		clear    func()
	}{
		{"chaining", func(k []byte, v int) error { c.Set(k, v); return nil }, c.Delete, c.Size, c.Entries, c.Iterator, c.Clear},
		{"open-addressing", o.Set, o.Delete, o.Size, o.Entries, o.Iterator, o.Clear},
	} {
		t.Run(backend.name, func(t *testing.T) {
			start := make(chan struct{})
			var wg sync.WaitGroup
			for worker := 0; worker < 4; worker++ {
				wg.Add(1)
				go func(worker int) {
					defer wg.Done()
					<-start
					for i := 0; i < 64; i++ {
						key := []byte{byte(worker), byte(i)}
						if err := backend.set(key, i); err != nil {
							t.Error(err)
							return
						}
						if i%2 == 0 {
							backend.delete(key)
						}
					}
				}(worker)
			}
			for reader := 0; reader < 4; reader++ {
				wg.Add(1)
				go func() {
					defer wg.Done()
					<-start
					for i := 0; i < 128; i++ {
						entries := backend.entries()
						for j := 1; j < len(entries); j++ {
							if bytes.Compare(entries[j-1].Key, entries[j].Key) >= 0 {
								t.Error("unsorted entries")
								return
							}
						}
						it := backend.iterator()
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
			reference := adapter.New[int]()
			for worker := 0; worker < 4; worker++ {
				for i := 1; i < 64; i += 2 {
					reference.Set([]byte{byte(worker), byte(i)}, i)
				}
			}
			actual, want := backend.entries(), reference.Entries()
			if len(actual) != len(want) {
				t.Fatalf("size %d want %d", len(actual), len(want))
			}
			for i := range want {
				if !bytes.Equal(actual[i].Key, want[i].Key) || actual[i].Value != want[i].Value {
					t.Fatalf("entry %d mismatch", i)
				}
			}
			snapshot := backend.iterator()
			backend.clear()
			if backend.size() != 0 {
				t.Fatal("Clear")
			}
			count := 0
			for {
				e, ok := snapshot.Next()
				if !ok {
					break
				}
				if !bytes.Equal(e.Key, want[count].Key) || e.Value != want[count].Value {
					t.Fatalf("snapshot %d", count)
				}
				count++
			}
			if count != 128 {
				t.Fatal("snapshot truncated")
			}
		})
	}
}
