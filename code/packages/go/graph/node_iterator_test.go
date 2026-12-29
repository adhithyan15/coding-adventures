package graph

import (
	"fmt"
	"math/rand"
	"slices"
	"sort"
	"sync"
	"testing"
)

// The model tracks registration separately from Graph's adjacency and index.
type nodeOrderModel struct {
	present map[string]bool
	order   []string
}

func newNodeOrderModel() *nodeOrderModel {
	return &nodeOrderModel{present: make(map[string]bool)}
}

func (m *nodeOrderModel) add(label string) {
	if !m.present[label] {
		m.present[label] = true
		m.order = append(m.order, label)
	}
}

func (m *nodeOrderModel) remove(label string) {
	if !m.present[label] {
		return
	}
	delete(m.present, label)
	for index, entry := range m.order {
		if entry == label {
			m.order = append(m.order[:index], m.order[index+1:]...)
			return
		}
	}
	panic("model registration missing")
}

func (m *nodeOrderModel) nodes(repr GraphRepr) []string {
	result := append([]string{}, m.order...)
	if repr == AdjacencyList {
		sort.Strings(result)
	}
	return result
}

// This same predicate checks actual reads and executed skip/stale mutants.
func acceptsNodeSequence(got, expected []string) bool { return slices.Equal(got, expected) }

func collectNodeIterator(iterator *NodeIterator) ([]string, error) {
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
	for repeat := 0; repeat < 2; repeat++ {
		if label, ok := iterator.Next(); ok || label != "" {
			return nil, fmt.Errorf("repeat exhaustion returned %q, %t", label, ok)
		}
	}
	return result, nil
}

func checkNodeSnapshot(t *testing.T, snapshot *GraphSnapshot, model *nodeOrderModel, repr GraphRepr) {
	t.Helper()
	got, err := collectNodeIterator(snapshot.NodesIterator())
	if err != nil {
		t.Fatal(err)
	}
	expected := model.nodes(repr)
	if !acceptsNodeSequence(got, expected) {
		t.Fatalf("%s: iterator %q, independent model %q", repr, got, expected)
	}
}

func TestSnapshotNodesIteratorFiniteAndCursors(t *testing.T) {
	labels := []string{"z", "", "é", "a\x00b"}
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		for mask := 0; mask < 1<<len(labels); mask++ {
			owner := NewConcurrentGraph(repr)
			model := newNodeOrderModel()
			for index, label := range labels {
				if mask&(1<<index) != 0 {
					if err := owner.AddNode(label); err != nil {
						t.Fatal(err)
					}
					model.add(label)
				}
			}
			snapshot := owner.Snapshot()
			checkNodeSnapshot(t, snapshot, model, repr)
			first, second := snapshot.NodesIterator(), snapshot.NodesIterator()
			expected := model.nodes(repr)
			if len(expected) > 0 {
				label, ok := first.Next()
				if !ok || label != expected[0] {
					t.Fatalf("%s mask %d first = %q, %t", repr, mask, label, ok)
				}
				copyValue := *first
				fromFirst, err := collectNodeIterator(first)
				if err != nil {
					t.Fatal(err)
				}
				fromCopy, err := collectNodeIterator(&copyValue)
				if err != nil || !slices.Equal(fromFirst, fromCopy) {
					t.Fatalf("%s mask %d copied cursor differs: %q, %q, %v", repr, mask, fromFirst, fromCopy, err)
				}
			}
			fromSecond, err := collectNodeIterator(second)
			if err != nil || !acceptsNodeSequence(fromSecond, expected) {
				t.Fatalf("%s mask %d independent cursor = %q, want %q: %v", repr, mask, fromSecond, expected, err)
			}
		}
	}
}

func TestSnapshotNodesIteratorDeleteReaddAndMutants(t *testing.T) {
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		owner := NewConcurrentGraph(repr)
		model := newNodeOrderModel()
		for _, label := range []string{"b", "", "a"} {
			if err := owner.AddNode(label); err != nil {
				t.Fatal(err)
			}
			model.add(label)
		}
		before := owner.Snapshot()
		beforeExpected := model.nodes(repr)
		if err := owner.RemoveNode("b"); err != nil {
			t.Fatal(err)
		}
		model.remove("b")
		if err := owner.AddNode("b"); err != nil {
			t.Fatal(err)
		}
		model.add("b")
		beforeModel := &nodeOrderModel{present: map[string]bool{"b": true, "": true, "a": true}, order: []string{"b", "", "a"}}
		checkNodeSnapshot(t, before, beforeModel, repr)
		checkNodeSnapshot(t, owner.Snapshot(), model, repr)
		afterExpected := model.nodes(repr)
		if acceptsNodeSequence(afterExpected[:len(afterExpected)-1], afterExpected) {
			t.Fatal("skipped-node mutant accepted")
		}
		if repr == AdjacencyMatrix && acceptsNodeSequence(beforeExpected, afterExpected) {
			t.Fatal("stale registration-order mutant accepted")
		}
	}
}

func runNodeIteratorHistory(t *testing.T, repr GraphRepr, data []byte) {
	t.Helper()
	owner := NewConcurrentGraph(repr)
	model := newNodeOrderModel()
	labels := []string{"", "a", "b\x00c", "é", "z"}
	for step, value := range data {
		label := labels[int(value>>1)%len(labels)]
		if value&1 == 0 {
			if err := owner.AddNode(label); err != nil {
				t.Fatalf("step %d: %v", step, err)
			}
			model.add(label)
		} else if model.present[label] {
			if err := owner.RemoveNode(label); err != nil {
				t.Fatalf("step %d: %v", step, err)
			}
			model.remove(label)
		}
		checkNodeSnapshot(t, owner.Snapshot(), model, repr)
	}
}

func TestSnapshotNodesIteratorSeededHistories(t *testing.T) {
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		for seed := int64(0); seed < 256; seed++ {
			data := make([]byte, 64)
			if _, err := rand.New(rand.NewSource(seed)).Read(data); err != nil {
				t.Fatal(err)
			}
			runNodeIteratorHistory(t, repr, data)
		}
	}
}

func FuzzSnapshotNodesIteratorHistory(f *testing.F) {
	for _, seed := range [][]byte{{}, {0, 2, 4, 1, 5}, {8, 6, 9, 10, 3}, {255, 0, 42, 17}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 256 {
			data = data[:256]
		}
		for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
			runNodeIteratorHistory(t, repr, data)
		}
	})
}

func TestSnapshotNodesIteratorRealThreadsAndPrecedence(t *testing.T) {
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		owner := NewConcurrentGraph(repr)
		for _, label := range []string{"z", "a"} {
			if err := owner.AddNode(label); err != nil {
				t.Fatal(err)
			}
		}
		before := owner.Snapshot()
		wantBefore := []string{"z", "a"}
		if repr == AdjacencyList {
			wantBefore = []string{"a", "z"}
		}
		start := make(chan struct{})
		results := make(chan []string, 2)
		var readers sync.WaitGroup
		for reader := 0; reader < 2; reader++ {
			readers.Add(1)
			go func() {
				defer readers.Done()
				<-start
				got, _ := collectNodeIterator(before.NodesIterator())
				results <- got
			}()
		}
		written := make(chan error, 1)
		go func() {
			<-start
			for index := 0; index < 128; index++ {
				label := fmt.Sprintf("temp-%d", index)
				if err := owner.AddNode(label); err != nil {
					written <- err
					return
				}
				if err := owner.RemoveNode(label); err != nil {
					written <- err
					return
				}
			}
			written <- owner.AddNode("after")
		}()
		close(start)
		readers.Wait()
		if err := <-written; err != nil {
			t.Fatal(err)
		}
		for reader := 0; reader < 2; reader++ {
			if got := <-results; !acceptsNodeSequence(got, wantBefore) {
				t.Fatalf("%s detached concurrent cursor = %q, want %q", repr, got, wantBefore)
			}
		}
		after := owner.Snapshot() // response-before-invocation after the writer completes
		wantAfter := append(append([]string{}, wantBefore...), "after")
		if repr == AdjacencyList {
			sort.Strings(wantAfter)
		}
		afterRead, err := collectNodeIterator(after.NodesIterator())
		if err != nil || !acceptsNodeSequence(afterRead, wantAfter) {
			t.Fatalf("%s post-write snapshot = %q, want %q: %v", repr, afterRead, wantAfter, err)
		}
		if got, _ := collectNodeIterator(before.NodesIterator()); !acceptsNodeSequence(got, wantBefore) {
			t.Fatalf("%s original snapshot changed after write: %q", repr, got)
		}
		if acceptsNodeSequence(wantBefore, wantAfter) {
			t.Fatal("stale post-write snapshot mutant accepted")
		}
	}
}
