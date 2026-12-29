package graph

import (
	"errors"
	"fmt"
	"math/rand"
	"slices"
	"sort"
	"sync"
	"sync/atomic"
	"testing"
)

// neighborModel is independent of Graph's adjacency storage and Neighbors.
type neighborModel struct {
	present map[string]bool
	edges   map[string]map[string]bool
}

func newNeighborModel() *neighborModel {
	return &neighborModel{present: make(map[string]bool), edges: make(map[string]map[string]bool)}
}

func (m *neighborModel) addNode(node string) {
	if !m.present[node] {
		m.present[node] = true
		m.edges[node] = make(map[string]bool)
	}
}

func (m *neighborModel) addEdge(left, right string) {
	m.addNode(left)
	m.addNode(right)
	m.edges[left][right] = true
	m.edges[right][left] = true
}

func (m *neighborModel) removeEdge(left, right string) bool {
	if !m.edges[left][right] {
		return false
	}
	delete(m.edges[left], right)
	delete(m.edges[right], left)
	return true
}

func (m *neighborModel) removeNode(node string) bool {
	if !m.present[node] {
		return false
	}
	for neighbor := range m.edges[node] {
		delete(m.edges[neighbor], node)
	}
	delete(m.edges, node)
	delete(m.present, node)
	return true
}

func (m *neighborModel) neighbors(node string) ([]string, bool) {
	if !m.present[node] {
		return nil, false
	}
	result := make([]string, 0, len(m.edges[node]))
	for neighbor := range m.edges[node] {
		result = append(result, neighbor)
	}
	sort.Strings(result)
	return result, true
}

// The same acceptance predicate is used by positive checks and mutants.
func acceptsNeighborOutcome(got []string, err error, want []string, present bool) bool {
	if !present {
		var missing *NodeNotFoundError
		return got == nil && errors.As(err, &missing)
	}
	return err == nil && slices.Equal(got, want)
}

func collectNeighbors(iterator *NodeIterator) ([]string, error) {
	result := make([]string, 0)
	for {
		label, ok := iterator.Next()
		if !ok {
			if label != "" {
				return nil, fmt.Errorf("exhaustion returned %q", label)
			}
			break
		}
		result = append(result, label)
	}
	for range 2 {
		if label, ok := iterator.Next(); ok || label != "" {
			return nil, fmt.Errorf("repeated exhaustion returned %q, %t", label, ok)
		}
	}
	return result, nil
}

func checkNeighborSnapshot(t *testing.T, snapshot *GraphSnapshot, model *neighborModel, node string) {
	t.Helper()
	want, present := model.neighbors(node)
	iterator, err := snapshot.NeighborsIterator(node)
	if !present {
		_, ordinaryErr := snapshot.Neighbors(node)
		var missing *NodeNotFoundError
		if iterator != nil || !acceptsNeighborOutcome(nil, err, want, false) ||
			!errors.As(err, &missing) || missing.Node != node ||
			ordinaryErr == nil || err.Error() != ordinaryErr.Error() {
			t.Fatalf("missing %q: iterator=%v error=%v, ordinary=%v", node, iterator, err, ordinaryErr)
		}
		return
	}
	if iterator == nil || err != nil {
		t.Fatalf("present %q: iterator=%v error=%v", node, iterator, err)
	}
	got, collectErr := collectNeighbors(iterator)
	if collectErr != nil || !acceptsNeighborOutcome(got, collectErr, want, true) {
		t.Fatalf("%q: iterator=%q, model=%q, error=%v", node, got, want, collectErr)
	}
}

func TestSnapshotNeighborsIteratorFiniteAndCursors(t *testing.T) {
	labels := []string{"z", "", "a\x00b"}
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		for nodeMask := 0; nodeMask < 1<<len(labels); nodeMask++ {
			for edgeMask := 0; edgeMask < 1<<6; edgeMask++ {
				owner := NewConcurrentGraph(repr)
				model := newNeighborModel()
				for i, label := range labels {
					if nodeMask&(1<<i) != 0 {
						if err := owner.AddNode(label); err != nil {
							t.Fatal(err)
						}
						model.addNode(label)
					}
				}
				bit := 0
				for i := range labels {
					for j := i; j < len(labels); j++ {
						if edgeMask&(1<<bit) != 0 && model.present[labels[i]] && model.present[labels[j]] {
							if err := owner.AddEdge(labels[i], labels[j], 0); err != nil {
								t.Fatal(err)
							}
							model.addEdge(labels[i], labels[j])
						}
						bit++
					}
				}
				snapshot := owner.Snapshot()
				for _, label := range append(append([]string{}, labels...), "absent") {
					checkNeighborSnapshot(t, snapshot, model, label)
				}
			}
		}
	}

	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		owner := NewConcurrentGraph(repr)
		for _, neighbor := range []string{"é", "", "a\x00b"} {
			if err := owner.AddEdge("root", neighbor, 0); err != nil {
				t.Fatal(err)
			}
		}
		if err := owner.AddEdge("root", "root", 1); err != nil {
			t.Fatal(err)
		}
		snapshot := owner.Snapshot()
		iterator, err := snapshot.NeighborsIterator("root")
		if err != nil {
			t.Fatal(err)
		}
		if label, ok := iterator.Next(); !ok || label != "" {
			t.Fatalf("empty label: %q %t", label, ok)
		}
		copyValue := *iterator
		if label, ok := iterator.Next(); !ok || label != "a\x00b" {
			t.Fatalf("original cursor: %q %t", label, ok)
		}
		if label, ok := copyValue.Next(); !ok || label != "a\x00b" {
			t.Fatalf("copied cursor: %q %t", label, ok)
		}
		fresh, err := snapshot.NeighborsIterator("root")
		if err != nil {
			t.Fatal(err)
		}
		if label, ok := fresh.Next(); !ok || label != "" {
			t.Fatalf("fresh cursor: %q %t", label, ok)
		}
		read, err := snapshot.Neighbors("root")
		if err != nil {
			t.Fatal(err)
		}
		read[0] = "caller mutation"
		again, err := snapshot.NeighborsIterator("root")
		if err != nil {
			t.Fatal(err)
		}
		got, err := collectNeighbors(again)
		if err != nil || !slices.Equal(got, []string{"", "a\x00b", "root", "é"}) {
			t.Fatalf("detached read: %q %v", got, err)
		}
		if err := owner.RemoveEdge("root", "a\x00b"); err != nil {
			t.Fatal(err)
		}
		if err := owner.AddEdge("root", "a\x00b", 1); err != nil {
			t.Fatal(err)
		}
		stable, err := snapshot.NeighborsIterator("root")
		if err != nil {
			t.Fatal(err)
		}
		got, err = collectNeighbors(stable)
		if err != nil || !slices.Equal(got, []string{"", "a\x00b", "root", "é"}) {
			t.Fatalf("old snapshot changed: %q %v", got, err)
		}
	}
}

func replayNeighborHistory(t *testing.T, data []byte) {
	t.Helper()
	labels := []string{"", "z", "a\x00b", "é"}
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		owner := NewConcurrentGraph(repr)
		model := newNeighborModel()
		for step, action := range data {
			if step >= 64 {
				break
			}
			left := labels[int(action>>3)%len(labels)]
			right := labels[int(action>>5)%len(labels)]
			switch action % 5 {
			case 0:
				if err := owner.AddNode(left); err != nil {
					t.Fatal(err)
				}
				model.addNode(left)
			case 1:
				if err := owner.AddEdge(left, right, 0); err != nil {
					t.Fatal(err)
				}
				model.addEdge(left, right)
			case 2:
				want := model.removeEdge(left, right)
				err := owner.RemoveEdge(left, right)
				if (err == nil) != want {
					t.Fatalf("remove edge %q,%q: %v", left, right, err)
				}
			case 3:
				want := model.removeNode(left)
				err := owner.RemoveNode(left)
				if (err == nil) != want {
					t.Fatalf("remove node %q: %v", left, err)
				}
			case 4:
				// Read below, after the model and owner have completed prior writes.
			}
			snapshot := owner.Snapshot()
			for _, label := range labels {
				checkNeighborSnapshot(t, snapshot, model, label)
			}
		}
	}
}

func TestSnapshotNeighborsIteratorSeededReplayAndMutants(t *testing.T) {
	for seed := int64(0); seed < 256; seed++ {
		bytes := make([]byte, 64)
		_, _ = rand.New(rand.NewSource(seed)).Read(bytes)
		replayNeighborHistory(t, bytes)
	}
	model := newNeighborModel()
	model.addEdge("root", "a")
	model.addEdge("root", "b")
	want, _ := model.neighbors("root")
	if !acceptsNeighborOutcome(want, nil, want, true) {
		t.Fatal("positive rejected")
	}
	if acceptsNeighborOutcome([]string{"a"}, nil, want, true) {
		t.Fatal("skipped neighbor accepted")
	}
	model.removeEdge("root", "a")
	post, _ := model.neighbors("root")
	if acceptsNeighborOutcome(want, nil, post, true) {
		t.Fatal("stale neighbor accepted")
	}
	if acceptsNeighborOutcome([]string{"b"}, nil, nil, false) {
		t.Fatal("missing outcome accepted")
	}
}

func FuzzSnapshotNeighborsIteratorHistory(f *testing.F) {
	f.Add([]byte{1, 11, 27, 45, 63, 81, 102, 123, 144})
	f.Add([]byte{0, 2, 17, 24, 37, 42, 58, 79, 99})
	f.Fuzz(func(t *testing.T, data []byte) { replayNeighborHistory(t, data) })
}

func TestSnapshotNeighborsIteratorRealThreadsAndPrecedence(t *testing.T) {
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		owner := NewConcurrentGraph(repr)
		for _, neighbor := range []string{"a", "b"} {
			if err := owner.AddEdge("root", neighbor, 1); err != nil {
				t.Fatal(err)
			}
		}
		before := owner.Snapshot()
		start := make(chan struct{})
		ready := make(chan struct{}, 3)
		readResults := make(chan []string, 2)
		var readers sync.WaitGroup
		for range 2 {
			iterator, err := before.NeighborsIterator("root")
			if err != nil {
				t.Fatal(err)
			}
			readers.Add(1)
			go func() {
				defer readers.Done()
				ready <- struct{}{}
				<-start
				got, _ := collectNeighbors(iterator)
				readResults <- got
			}()
		}
		var clock atomic.Uint64
		type writeResult struct {
			stamp uint64
			err   error
		}
		written := make(chan writeResult, 1)
		go func() {
			ready <- struct{}{}
			<-start
			if err := owner.RemoveEdge("root", "a"); err != nil {
				written <- writeResult{err: err}
				return
			}
			if err := owner.AddEdge("root", "c", 1); err != nil {
				written <- writeResult{err: err}
				return
			}
			written <- writeResult{stamp: clock.Add(1)}
		}()
		for range 3 {
			<-ready
		}
		close(start)
		result := <-written
		if result.err != nil {
			t.Fatal(result.err)
		}
		postInvocation := clock.Add(1)
		if result.stamp == 0 || result.stamp >= postInvocation {
			t.Fatal("response-before-invocation violated")
		}
		post := owner.Snapshot()
		postIterator, err := post.NeighborsIterator("root")
		if err != nil {
			t.Fatal(err)
		}
		gotPost, err := collectNeighbors(postIterator)
		model := newNeighborModel()
		model.addEdge("root", "b")
		model.addEdge("root", "c")
		wantPost, _ := model.neighbors("root")
		if err != nil || !acceptsNeighborOutcome(gotPost, err, wantPost, true) {
			t.Fatalf("post-write read: %q vs %q (%v)", gotPost, wantPost, err)
		}
		if acceptsNeighborOutcome([]string{"a", "b"}, nil, wantPost, true) {
			t.Fatal("stale post-write snapshot accepted")
		}
		readers.Wait()
		close(readResults)
		for gotBefore := range readResults {
			if !slices.Equal(gotBefore, []string{"a", "b"}) {
				t.Fatalf("old snapshot changed: %q", gotBefore)
			}
		}
	}
}
