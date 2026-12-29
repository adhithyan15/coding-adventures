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

// weightedNeighborModel tracks undirected weighted adjacency independently of
// Graph's list, matrix, and weighted-neighbor read implementations.
type weightedNeighborModel struct {
	present map[string]bool
	edges   map[string]map[string]float64
}

func newWeightedNeighborModel() *weightedNeighborModel {
	return &weightedNeighborModel{present: map[string]bool{}, edges: map[string]map[string]float64{}}
}

func (m *weightedNeighborModel) addNode(node string) {
	if !m.present[node] {
		m.present[node] = true
		m.edges[node] = map[string]float64{}
	}
}

func (m *weightedNeighborModel) addEdge(left, right string, weight float64) {
	if weight == 0 {
		weight = 1
	}
	m.addNode(left)
	m.addNode(right)
	m.edges[left][right] = weight
	m.edges[right][left] = weight
}

func (m *weightedNeighborModel) removeEdge(left, right string) bool {
	if !m.present[left] || !m.present[right] {
		return false
	}
	if _, found := m.edges[left][right]; !found {
		return false
	}
	delete(m.edges[left], right)
	delete(m.edges[right], left)
	return true
}

func (m *weightedNeighborModel) removeNode(node string) bool {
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

func (m *weightedNeighborModel) neighbors(node string) ([]WeightedNeighbor, bool) {
	if !m.present[node] {
		return nil, false
	}
	nodes := make([]string, 0, len(m.edges[node]))
	for neighbor := range m.edges[node] {
		nodes = append(nodes, neighbor)
	}
	sort.Strings(nodes)
	result := make([]WeightedNeighbor, 0, len(nodes))
	for _, neighbor := range nodes {
		result = append(result, WeightedNeighbor{Node: neighbor, Weight: m.edges[node][neighbor]})
	}
	return result, true
}

// Positives and deliberately wrong outcomes use this same acceptance rule.
func acceptsWeightedNeighborOutcome(got []WeightedNeighbor, err error, want []WeightedNeighbor, present bool) bool {
	if !present {
		var missing *NodeNotFoundError
		return got == nil && errors.As(err, &missing)
	}
	return err == nil && slices.Equal(got, want)
}

func collectWeightedNeighbors(iterator *WeightedNeighborIterator) ([]WeightedNeighbor, error) {
	result := make([]WeightedNeighbor, 0)
	for {
		neighbor, ok := iterator.Next()
		if !ok {
			if neighbor != (WeightedNeighbor{}) {
				return nil, fmt.Errorf("exhaustion returned %+v", neighbor)
			}
			break
		}
		result = append(result, neighbor)
	}
	for range 2 {
		if neighbor, ok := iterator.Next(); ok || neighbor != (WeightedNeighbor{}) {
			return nil, fmt.Errorf("repeated exhaustion returned %+v, %t", neighbor, ok)
		}
	}
	return result, nil
}

func checkWeightedNeighborSnapshot(t *testing.T, snapshot *GraphSnapshot, model *weightedNeighborModel, node string) {
	t.Helper()
	want, present := model.neighbors(node)
	iterator, err := snapshot.NeighborsWeightedIterator(node)
	if !present {
		_, ordinaryErr := snapshot.NeighborsWeighted(node)
		var missing *NodeNotFoundError
		if iterator != nil || !acceptsWeightedNeighborOutcome(nil, err, want, false) ||
			!errors.As(err, &missing) || missing.Node != node ||
			ordinaryErr == nil || err.Error() != ordinaryErr.Error() {
			t.Fatalf("missing %q: iterator=%v error=%v ordinary=%v", node, iterator, err, ordinaryErr)
		}
		return
	}
	if iterator == nil || err != nil {
		t.Fatalf("present %q: iterator=%v error=%v", node, iterator, err)
	}
	got, collectErr := collectWeightedNeighbors(iterator)
	if collectErr != nil || !acceptsWeightedNeighborOutcome(got, collectErr, want, true) {
		t.Fatalf("%q: iterator=%+v model=%+v error=%v", node, got, want, collectErr)
	}
}

func TestSnapshotWeightedNeighborsIteratorFiniteAndCursors(t *testing.T) {
	labels := []string{"z", "", "a\x00b"}
	weights := []float64{0, 2, 5}
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		for state := 0; state < 729; state++ { // 3^6 unordered pairs, including loops.
			owner := NewConcurrentGraph(repr)
			model := newWeightedNeighborModel()
			for _, label := range labels {
				if err := owner.AddNode(label); err != nil {
					t.Fatal(err)
				}
				model.addNode(label)
			}
			remaining := state
			for i := range labels {
				for j := i; j < len(labels); j++ {
					choice := remaining % 3
					remaining /= 3
					if choice != 0 {
						weight := weights[choice-1]
						if err := owner.AddEdge(labels[i], labels[j], weight); err != nil {
							t.Fatal(err)
						}
						model.addEdge(labels[i], labels[j], weight)
					}
				}
			}
			snapshot := owner.Snapshot()
			for _, label := range append(append([]string{}, labels...), "absent") {
				checkWeightedNeighborSnapshot(t, snapshot, model, label)
			}
		}
	}

	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		owner := NewConcurrentGraph(repr)
		for _, edge := range []WeightedNeighbor{{"é", 5}, {"", 0}, {"a\x00b", 2}, {"root", 7}} {
			if err := owner.AddEdge("root", edge.Node, edge.Weight); err != nil {
				t.Fatal(err)
			}
		}
		snapshot := owner.Snapshot()
		iterator, err := snapshot.NeighborsWeightedIterator("root")
		if err != nil {
			t.Fatal(err)
		}
		if got, ok := iterator.Next(); !ok || got != (WeightedNeighbor{"", 1}) {
			t.Fatalf("empty-label/default weight: %+v %t", got, ok)
		}
		copied := *iterator
		if got, ok := iterator.Next(); !ok || got != (WeightedNeighbor{"a\x00b", 2}) {
			t.Fatalf("original cursor: %+v %t", got, ok)
		}
		if got, ok := copied.Next(); !ok || got != (WeightedNeighbor{"a\x00b", 2}) {
			t.Fatalf("copied cursor: %+v %t", got, ok)
		}
		fresh, err := snapshot.NeighborsWeightedIterator("root")
		if err != nil {
			t.Fatal(err)
		}
		if got, ok := fresh.Next(); !ok || got != (WeightedNeighbor{"", 1}) {
			t.Fatalf("fresh cursor: %+v %t", got, ok)
		}
		read, err := snapshot.NeighborsWeighted("root")
		if err != nil {
			t.Fatal(err)
		}
		read[""] = 99
		delete(read, "a\x00b")
		if err := owner.RemoveEdge("root", "a\x00b"); err != nil {
			t.Fatal(err)
		}
		if err := owner.AddEdge("root", "é", 9); err != nil {
			t.Fatal(err)
		}
		old, err := snapshot.NeighborsWeightedIterator("root")
		if err != nil {
			t.Fatal(err)
		}
		got, err := collectWeightedNeighbors(old)
		want := []WeightedNeighbor{{"", 1}, {"a\x00b", 2}, {"root", 7}, {"é", 5}}
		if err != nil || !slices.Equal(got, want) {
			t.Fatalf("old detached snapshot: %+v, %v", got, err)
		}
		post, err := owner.Snapshot().NeighborsWeightedIterator("root")
		if err != nil {
			t.Fatal(err)
		}
		got, err = collectWeightedNeighbors(post)
		want = []WeightedNeighbor{{"", 1}, {"root", 7}, {"é", 9}}
		if err != nil || !slices.Equal(got, want) {
			t.Fatalf("post-write snapshot: %+v, %v", got, err)
		}
	}
}

func replayWeightedNeighborHistory(t *testing.T, data []byte) {
	t.Helper()
	labels := []string{"", "z", "a\x00b", "é"}
	weights := []float64{0, 2, 5}
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		owner := NewConcurrentGraph(repr)
		model := newWeightedNeighborModel()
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
				weight := weights[int(action>>1)%len(weights)]
				if err := owner.AddEdge(left, right, weight); err != nil {
					t.Fatal(err)
				}
				model.addEdge(left, right, weight)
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
				// The read below checks state after all preceding writes.
			}
			snapshot := owner.Snapshot()
			for _, label := range labels {
				checkWeightedNeighborSnapshot(t, snapshot, model, label)
			}
		}
	}
}

func TestSnapshotWeightedNeighborsIteratorSeededReplayAndMutants(t *testing.T) {
	for seed := int64(0); seed < 256; seed++ {
		data := make([]byte, 64)
		_, _ = rand.New(rand.NewSource(seed)).Read(data)
		replayWeightedNeighborHistory(t, data)
	}
	model := newWeightedNeighborModel()
	model.addEdge("root", "a", 2)
	model.addEdge("root", "b", 5)
	want, _ := model.neighbors("root")
	if !acceptsWeightedNeighborOutcome(want, nil, want, true) {
		t.Fatal("positive outcome rejected")
	}
	if acceptsWeightedNeighborOutcome([]WeightedNeighbor{{"b", 5}}, nil, want, true) {
		t.Fatal("skipped neighbor accepted")
	}
	model.addEdge("root", "a", 7)
	post, _ := model.neighbors("root")
	if acceptsWeightedNeighborOutcome(want, nil, post, true) {
		t.Fatal("stale weight accepted")
	}
	model.removeNode("root")
	if acceptsWeightedNeighborOutcome(post, nil, nil, false) {
		t.Fatal("missing-node stale result accepted")
	}
}

func FuzzSnapshotWeightedNeighborsIteratorHistory(f *testing.F) {
	f.Add([]byte{1, 11, 27, 45, 63, 81, 102, 123, 144})
	f.Add([]byte{0, 2, 17, 24, 37, 42, 58, 79, 99})
	f.Fuzz(func(t *testing.T, data []byte) { replayWeightedNeighborHistory(t, data) })
}

func TestSnapshotWeightedNeighborsIteratorRealThreadsAndPrecedence(t *testing.T) {
	for _, repr := range []GraphRepr{AdjacencyList, AdjacencyMatrix} {
		owner := NewConcurrentGraph(repr)
		for _, edge := range []WeightedNeighbor{{"a", 2}, {"b", 5}} {
			if err := owner.AddEdge("root", edge.Node, edge.Weight); err != nil {
				t.Fatal(err)
			}
		}
		before := owner.Snapshot()
		start := make(chan struct{})
		ready := make(chan struct{}, 3)
		readResults := make(chan []WeightedNeighbor, 2)
		var readers sync.WaitGroup
		for range 2 {
			iterator, err := before.NeighborsWeightedIterator("root")
			if err != nil {
				t.Fatal(err)
			}
			readers.Add(1)
			go func() {
				defer readers.Done()
				ready <- struct{}{}
				<-start
				got, _ := collectWeightedNeighbors(iterator)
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
			if err := owner.AddEdge("root", "b", 9); err != nil {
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
		postModel := newWeightedNeighborModel()
		postModel.addEdge("root", "b", 9)
		post, err := owner.Snapshot().NeighborsWeightedIterator("root")
		if err != nil {
			t.Fatal(err)
		}
		gotPost, err := collectWeightedNeighbors(post)
		wantPost, _ := postModel.neighbors("root")
		if err != nil || !acceptsWeightedNeighborOutcome(gotPost, err, wantPost, true) {
			t.Fatalf("post-write read: %+v vs %+v (%v)", gotPost, wantPost, err)
		}
		if acceptsWeightedNeighborOutcome([]WeightedNeighbor{{"a", 2}, {"b", 5}}, nil, wantPost, true) {
			t.Fatal("stale post-write result accepted")
		}
		readers.Wait()
		close(readResults)
		for gotBefore := range readResults {
			if !slices.Equal(gotBefore, []WeightedNeighbor{{"a", 2}, {"b", 5}}) {
				t.Fatalf("old snapshot changed: %+v", gotBefore)
			}
		}
	}
}
