package hashmapvariantsbench

import (
	"bytes"
	"sync"
	"testing"

	concurrent "github.com/adhithyan15/coding-adventures/code/packages/go/concurrent-hash-map"
	adapter "github.com/adhithyan15/coding-adventures/code/packages/go/hash-map"
)

func TestConcurrentMapExternalConsumer(t *testing.T) {
	m := concurrent.New[int]()
	start := make(chan struct{})
	var wg sync.WaitGroup
	for worker := 0; worker < 4; worker++ {
		wg.Add(1)
		go func(worker int) {
			defer wg.Done()
			<-start
			for i := 0; i < 64; i++ {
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
			for i := 0; i < 128; i++ {
				entries := m.Entries()
				for j := 1; j < len(entries); j++ {
					if bytes.Compare(entries[j-1].Key, entries[j].Key) >= 0 {
						t.Error("entries not sorted")
						return
					}
				}
				it := m.Iterator()
				var previous []byte
				first := true
				for {
					entry, ok := it.Next()
					if !ok {
						break
					}
					if !first && bytes.Compare(previous, entry.Key) >= 0 {
						t.Error("cursor not sorted")
						return
					}
					previous = entry.Key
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
	actual, want := m.Entries(), reference.Entries()
	if len(actual) != len(want) {
		t.Fatalf("size %d want %d", len(actual), len(want))
	}
	for i := range want {
		if !bytes.Equal(actual[i].Key, want[i].Key) || actual[i].Value != want[i].Value {
			t.Fatalf("entry %d mismatch", i)
		}
	}
	snapshot := m.Iterator()
	clone := m.Clone()
	m.Clear()
	if clone.Size() != 128 {
		t.Fatal("clone lost entries")
	}
	count := 0
	for {
		entry, ok := snapshot.Next()
		if !ok {
			break
		}
		if !bytes.Equal(entry.Key, want[count].Key) || entry.Value != want[count].Value {
			t.Fatalf("snapshot entry %d", count)
		}
		count++
	}
	if count != 128 {
		t.Fatal("snapshot truncated")
	}
}
