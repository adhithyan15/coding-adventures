package graph

import (
	"container/heap"
	"errors"
	"fmt"
	"math"
	"sort"
)

func BFS(g *Graph, start string) ([]string, error) {
	if !g.HasNode(start) {
		return nil, &NodeNotFoundError{Node: start}
	}

	visited := map[string]bool{start: true}
	queue := []string{start}
	result := make([]string, 0, g.Size())

	for len(queue) > 0 {
		node := queue[0]
		queue = queue[1:]
		result = append(result, node)

		neighbors, _ := g.Neighbors(node)
		for _, neighbor := range neighbors {
			if !visited[neighbor] {
				visited[neighbor] = true
				queue = append(queue, neighbor)
			}
		}
	}

	return result, nil
}

func DFS(g *Graph, start string) ([]string, error) {
	if !g.HasNode(start) {
		return nil, &NodeNotFoundError{Node: start}
	}

	visited := map[string]bool{}
	stack := []string{start}
	result := make([]string, 0, g.Size())

	for len(stack) > 0 {
		node := stack[len(stack)-1]
		stack = stack[:len(stack)-1]
		if visited[node] {
			continue
		}

		visited[node] = true
		result = append(result, node)

		neighbors, _ := g.Neighbors(node)
		for i := len(neighbors) - 1; i >= 0; i-- {
			neighbor := neighbors[i]
			if !visited[neighbor] {
				stack = append(stack, neighbor)
			}
		}
	}

	return result, nil
}

// EulerianTrail returns a walk that consumes each undirected edge once.
// The boolean distinguishes an edge-free successful empty walk from failure.
// A loop has two degree incidences but only one traversable edge identity.
func EulerianTrail(g *Graph) ([]string, bool) {
	edges := g.Edges()
	if len(edges) == 0 {
		return []string{}, true
	}
	incidence := make(map[string][]string, g.Size())
	degree := make(map[string]int, g.Size())
	for _, edge := range edges {
		left, right := canonicalEndpoints(edge.Left, edge.Right)
		incidence[left] = append(incidence[left], right)
		if left == right {
			degree[left] += 2
		} else {
			incidence[right] = append(incidence[right], left)
			degree[left]++
			degree[right]++
		}
	}
	// Compare every non-isolated start, sort odd candidates, and sort each
	// incidence list: matrix Nodes preserves insertion order, but the chosen
	// start and next edge must not depend on it or on edge-weight ordering.
	nodes := g.Nodes()
	start := ""
	haveStart := false
	odds := make([]string, 0, 2)
	for _, node := range nodes {
		if degree[node] == 0 {
			continue
		}
		if !haveStart || node < start {
			start = node
			haveStart = true
		}
		if degree[node]%2 != 0 {
			odds = append(odds, node)
		}
		sort.Strings(incidence[node])
	}
	sort.Strings(odds)
	if len(odds) != 0 && len(odds) != 2 {
		return nil, false
	}
	if len(odds) == 2 {
		start = odds[0]
	}
	used := make(map[edgeIdentity]bool, len(edges))
	cursor := make(map[string]int, len(incidence))
	stack := []string{start}
	reverse := make([]string, 0, len(edges)+1)
	for len(stack) > 0 {
		node := stack[len(stack)-1]
		neighbors := incidence[node]
		for cursor[node] < len(neighbors) && used[edgeKey(node, neighbors[cursor[node]])] {
			cursor[node]++
		}
		if cursor[node] == len(neighbors) {
			reverse = append(reverse, node)
			stack = stack[:len(stack)-1]
			continue
		}
		next := neighbors[cursor[node]]
		cursor[node]++
		used[edgeKey(node, next)] = true
		stack = append(stack, next)
	}
	// An Eulerian component can coexist with an edge-bearing component.
	if len(reverse) != len(edges)+1 {
		return nil, false
	}
	for i, j := 0, len(reverse)-1; i < j; i, j = i+1, j-1 {
		reverse[i], reverse[j] = reverse[j], reverse[i]
	}
	return reverse, true
}

func IsConnected(g *Graph) bool {
	nodes := g.Nodes()
	if len(nodes) == 0 {
		return true
	}
	visited, _ := BFS(g, nodes[0])
	return len(visited) == len(nodes)
}

func ConnectedComponents(g *Graph) [][]string {
	nodes := g.Nodes()
	visited := map[string]bool{}
	components := make([][]string, 0)

	for _, node := range nodes {
		if visited[node] {
			continue
		}

		component, _ := BFS(g, node)
		for _, member := range component {
			visited[member] = true
		}
		components = append(components, component)
	}

	return components
}

// ArticulationPoints returns the graph's cut vertices in lexical order. A
// vertex is an articulation point when removing it (and its incident edges)
// increases the number of connected components. Isolated vertices and
// self-loops do not change the result. Traversal uses Tarjan's low-link
// algorithm: O(V+E+A log A) for adjacency lists and O(V²+A log A) for
// adjacency matrices, including the sort of A returned points. For adjacency
// lists, map iteration order may vary, but it cannot affect the returned set.
func ArticulationPoints(g *Graph) []string {
	var nodes []string
	if g.repr == AdjacencyList {
		nodes = make([]string, 0, len(g.adj))
		for node := range g.adj {
			nodes = append(nodes, node)
		}
	} else {
		nodes = g.nodeList
	}
	discovery := make(map[string]int, len(nodes))
	low := make(map[string]int, len(nodes))
	parent := make(map[string]string, len(nodes))
	children := make(map[string]int, len(nodes))
	points := make(map[string]bool)
	time := 0

	var visit func(string)
	visit = func(node string) {
		time++
		discovery[node] = time
		low[node] = time

		var neighbors []string
		if g.repr == AdjacencyList {
			neighbors = make([]string, 0, len(g.adj[node]))
			for neighbor := range g.adj[node] {
				neighbors = append(neighbors, neighbor)
			}
		} else {
			index := g.nodeIndex[node]
			neighbors = make([]string, 0)
			for col, weight := range g.matrix[index] {
				if weight != 0 {
					neighbors = append(neighbors, g.nodeList[col])
				}
			}
		}

		for _, neighbor := range neighbors {
			if _, seen := discovery[neighbor]; !seen {
				parent[neighbor] = node
				children[node]++
				visit(neighbor)
				if low[neighbor] < low[node] {
					low[node] = low[neighbor]
				}
				if _, hasParent := parent[node]; hasParent && low[neighbor] >= discovery[node] {
					points[node] = true
				}
			} else if p, hasParent := parent[node]; !hasParent || neighbor != p {
				if discovery[neighbor] < low[node] {
					low[node] = discovery[neighbor]
				}
			}
		}
	}

	for _, node := range nodes {
		if _, seen := discovery[node]; seen {
			continue
		}
		visit(node)
		if children[node] > 1 {
			points[node] = true
		}
	}

	result := make([]string, 0, len(points))
	for node := range points {
		result = append(result, node)
	}
	sort.Strings(result)
	return result
}

// Bridges returns the undirected edges whose removal increases the number of
// connected components. The result is ordered lexicographically by Left, then
// Right, and each edge retains its stored weight. The graph representations
// store at most one edge per endpoint pair, so parallel edges cannot be
// distinguished by this query.
//
// Tarjan's low-link traversal takes O(V+E) time before deterministic ordering.
// The package's sorted node and neighbor views and the final bridge ordering
// add sorting costs. A DFS tree edge (u,v) is a bridge exactly when no
// descendant of v can reach u or an ancestor of u without using that tree
// edge. A self-loop is never a tree edge and therefore is never a bridge.
func Bridges(g *Graph) []WeightedEdge {
	nodes := g.Nodes()
	discovery := make(map[string]int, len(nodes))
	low := make(map[string]int, len(nodes))
	bridges := make([]WeightedEdge, 0)
	time := 0

	var visit func(node, parent string)
	visit = func(node, parent string) {
		time++
		discovery[node] = time
		low[node] = time
		neighbors, _ := g.Neighbors(node)
		for _, neighbor := range neighbors {
			if neighbor == parent {
				continue
			}
			if discovery[neighbor] == 0 {
				visit(neighbor, node)
				if low[neighbor] < low[node] {
					low[node] = low[neighbor]
				}
				if low[neighbor] > discovery[node] {
					weight, _ := g.EdgeWeight(node, neighbor)
					left, right := canonicalEndpoints(node, neighbor)
					bridges = append(bridges, WeightedEdge{Left: left, Right: right, Weight: weight})
				}
			} else if discovery[neighbor] < low[node] {
				low[node] = discovery[neighbor]
			}
		}
	}

	for _, node := range nodes {
		if discovery[node] == 0 {
			visit(node, "")
		}
	}
	sort.Slice(bridges, func(i, j int) bool {
		if bridges[i].Left != bridges[j].Left {
			return bridges[i].Left < bridges[j].Left
		}
		return bridges[i].Right < bridges[j].Right
	})
	return bridges
}

// HasCycle treats a self-loop as a cycle. Parent presence is separate from
// its label because an empty string is a valid graph node. Each explicit DFS
// frame retains its neighbor cursor, avoiding recursion on deep paths.
func HasCycle(g *Graph) bool {
	type frame struct {
		node      string
		parent    string
		hasParent bool
		neighbors []string
		next      int
	}
	visited := make(map[string]bool, g.Size())
	for _, root := range g.Nodes() {
		if visited[root] {
			continue
		}
		neighbors, _ := g.Neighbors(root)
		visited[root] = true
		stack := []frame{{node: root, neighbors: neighbors}}
		for len(stack) > 0 {
			top := &stack[len(stack)-1]
			if top.next == len(top.neighbors) {
				stack = stack[:len(stack)-1]
				continue
			}
			neighbor := top.neighbors[top.next]
			top.next++
			if !visited[neighbor] {
				childNeighbors, _ := g.Neighbors(neighbor)
				visited[neighbor] = true
				stack = append(stack, frame{node: neighbor, parent: top.node, hasParent: true, neighbors: childNeighbors})
			} else if !top.hasParent || neighbor != top.parent {
				return true
			}
		}
	}
	return false
}

type shortestPathItem struct {
	node     string
	distance float64
	index    int
}

type shortestPathHeap []*shortestPathItem

func (h shortestPathHeap) Len() int { return len(h) }
func (h shortestPathHeap) Less(i, j int) bool {
	if h[i].distance != h[j].distance {
		return h[i].distance < h[j].distance
	}
	return h[i].node < h[j].node
}
func (h shortestPathHeap) Swap(i, j int) {
	h[i], h[j] = h[j], h[i]
	h[i].index = i
	h[j].index = j
}
func (h *shortestPathHeap) Push(x any) {
	item := x.(*shortestPathItem)
	item.index = len(*h)
	*h = append(*h, item)
}
func (h *shortestPathHeap) Pop() any {
	old := *h
	n := len(old)
	item := old[n-1]
	*h = old[:n-1]
	return item
}

func validateShortestPathWeights(g *Graph) error {
	// Dijkstra's algorithm only terminates with correct results when all edge
	// weights are finite and non-negative. Validate the complete graph before
	// endpoint shortcuts: an unrelated negative edge in an undirected graph is
	// itself a negative cycle and can otherwise cause unbounded relaxation.
	if g.repr == AdjacencyList {
		for left, neighbors := range g.adj {
			for right, weight := range neighbors {
				if weight < 0 || math.IsNaN(weight) || math.IsInf(weight, 0) {
					return fmt.Errorf("shortest path requires finite, non-negative edge weights; edge %q-%q has weight %v", left, right, weight)
				}
			}
		}
		return nil
	}

	for row, weights := range g.matrix {
		for col, weight := range weights {
			if weight != 0 && (weight < 0 || math.IsNaN(weight) || math.IsInf(weight, 0)) {
				return fmt.Errorf("shortest path requires finite, non-negative edge weights; edge %q-%q has weight %v", g.nodeList[row], g.nodeList[col], weight)
			}
		}
	}
	return nil
}

func ShortestPath(g *Graph, start, end string) ([]string, error) {
	if err := validateShortestPathWeights(g); err != nil {
		return nil, err
	}

	if !g.HasNode(start) {
		return nil, &NodeNotFoundError{Node: start}
	}
	if !g.HasNode(end) {
		return nil, &NodeNotFoundError{Node: end}
	}
	if start == end {
		return []string{start}, nil
	}

	dist := make(map[string]float64, g.Size())
	prev := make(map[string]string, g.Size())
	for _, node := range g.Nodes() {
		dist[node] = math.Inf(1)
	}
	dist[start] = 0

	pq := shortestPathHeap{&shortestPathItem{node: start, distance: 0}}
	heap.Init(&pq)

	for pq.Len() > 0 {
		item := heap.Pop(&pq).(*shortestPathItem)
		if item.distance > dist[item.node] {
			continue
		}
		if item.node == end {
			break
		}
		neighbors, _ := g.NeighborsWeighted(item.node)
		keys := make([]string, 0, len(neighbors))
		for neighbor := range neighbors {
			keys = append(keys, neighbor)
		}
		sort.Strings(keys)
		for _, neighbor := range keys {
			alt := dist[item.node] + neighbors[neighbor]
			// Positive infinity is the unreachable marker. An overflowing
			// candidate is not a finite path, so leave it out of the heap.
			if math.IsInf(alt, 1) {
				continue
			}
			if alt < dist[neighbor] {
				dist[neighbor] = alt
				prev[neighbor] = item.node
				heap.Push(&pq, &shortestPathItem{node: neighbor, distance: alt})
			}
		}
	}

	if math.IsInf(dist[end], 1) {
		// Dijkstra cannot distinguish a disconnected target from a target
		// reachable only through sums that overflow float64. Check topology
		// only in this exceptional case to preserve the ordinary fast path.
		reachable, err := BFS(g, start)
		if err == nil {
			for _, node := range reachable {
				if node == end {
					return nil, ErrPathDistanceOverflow
				}
			}
		}
		return []string{}, nil
	}

	path := []string{end}
	for current := end; current != start; {
		parent, ok := prev[current]
		if !ok {
			return []string{}, nil
		}
		path = append(path, parent)
		current = parent
	}

	for i, j := 0, len(path)-1; i < j; i, j = i+1, j-1 {
		path[i], path[j] = path[j], path[i]
	}
	return path, nil
}

type disjointSet struct {
	parent map[string]string
	rank   map[string]int
}

func newDisjointSet(nodes []string) *disjointSet {
	ds := &disjointSet{
		parent: make(map[string]string, len(nodes)),
		rank:   make(map[string]int, len(nodes)),
	}
	for _, node := range nodes {
		ds.parent[node] = node
		ds.rank[node] = 0
	}
	return ds
}

func (ds *disjointSet) find(node string) string {
	if ds.parent[node] != node {
		ds.parent[node] = ds.find(ds.parent[node])
	}
	return ds.parent[node]
}

func (ds *disjointSet) union(left, right string) {
	leftRoot := ds.find(left)
	rightRoot := ds.find(right)
	if leftRoot == rightRoot {
		return
	}
	if ds.rank[leftRoot] < ds.rank[rightRoot] {
		ds.parent[leftRoot] = rightRoot
	} else if ds.rank[leftRoot] > ds.rank[rightRoot] {
		ds.parent[rightRoot] = leftRoot
	} else {
		ds.parent[rightRoot] = leftRoot
		ds.rank[leftRoot]++
	}
}

// validateFiniteSpanningWeights scans storage before Graph.Edges sorts by
// weight: NaN would otherwise make that comparator an invalid ordering.
// Check the whole graph, including loops and disconnected components.
func validateFiniteSpanningWeights(g *Graph, operation string) error {
	if g.repr == AdjacencyList {
		for left, neighbors := range g.adj {
			for right, weight := range neighbors {
				if math.IsNaN(weight) || math.IsInf(weight, 0) {
					return fmt.Errorf("%s requires finite edge weights; edge %q-%q has weight %v", operation, left, right, weight)
				}
			}
		}
	} else {
		for row, weights := range g.matrix {
			for col, weight := range weights {
				if weight != 0 && (math.IsNaN(weight) || math.IsInf(weight, 0)) {
					return fmt.Errorf("%s requires finite edge weights; edge %q-%q has weight %v", operation, g.nodeList[row], g.nodeList[col], weight)
				}
			}
		}
	}
	return nil
}

func MinimumSpanningTree(g *Graph) ([]WeightedEdge, error) {
	if err := validateFiniteSpanningWeights(g, "minimum spanning tree"); err != nil {
		return nil, err
	}
	if g.Size() == 0 || g.Size() == 1 {
		return []WeightedEdge{}, nil
	}
	if !IsConnected(g) {
		return nil, errors.New("graph is not connected")
	}

	edges := g.Edges()
	ds := newDisjointSet(g.Nodes())
	result := make([]WeightedEdge, 0, g.Size()-1)

	for _, edge := range edges {
		if ds.find(edge.Left) == ds.find(edge.Right) {
			continue
		}
		ds.union(edge.Left, edge.Right)
		result = append(result, edge)
		if len(result) == g.Size()-1 {
			break
		}
	}

	return result, nil
}

// MinimumSpanningForestResult contains a deterministic minimum spanning forest.
// Components includes every graph node, including isolated nodes.
type MinimumSpanningForestResult struct {
	Edges       []WeightedEdge
	Components  [][]string
	TotalWeight float64
}

// ErrForestWeightOverflow is returned when adding selected finite edge weights
// in deterministic edge order produces a non-finite float64 intermediate total.
var ErrForestWeightOverflow = errors.New("minimum spanning forest total weight exceeds float64 range")

// MinimumSpanningForest computes a deterministic minimum spanning forest.
// Unlike MinimumSpanningTree, disconnected and empty graphs are valid inputs.
// Finite negative weights are supported; stored non-finite weights are rejected.
// The total uses float64 addition in selected-edge order and errors if any
// intermediate total is non-finite, even if later cancellation could recover.
func MinimumSpanningForest(g *Graph) (MinimumSpanningForestResult, error) {
	nodes := g.Nodes()
	result := MinimumSpanningForestResult{Edges: []WeightedEdge{}, Components: [][]string{}}
	if err := validateFiniteSpanningWeights(g, "minimum spanning forest"); err != nil {
		return MinimumSpanningForestResult{}, err
	}
	edges := g.Edges()
	// Graph.Edges preserves representation-specific endpoint orientation. Canonicalize
	// here so equal-weight choices stay identical across adjacency list and matrix.
	for i := range edges {
		if edges[i].Right < edges[i].Left {
			edges[i].Left, edges[i].Right = edges[i].Right, edges[i].Left
		}
	}
	sort.Slice(edges, func(i, j int) bool {
		if edges[i].Weight != edges[j].Weight {
			return edges[i].Weight < edges[j].Weight
		}
		if edges[i].Left != edges[j].Left {
			return edges[i].Left < edges[j].Left
		}
		return edges[i].Right < edges[j].Right
	})
	ds := newDisjointSet(nodes)
	for _, edge := range edges {
		if edge.Left == edge.Right || ds.find(edge.Left) == ds.find(edge.Right) {
			continue
		}
		nextTotal := result.TotalWeight + edge.Weight
		if math.IsNaN(nextTotal) || math.IsInf(nextTotal, 0) {
			return MinimumSpanningForestResult{}, ErrForestWeightOverflow
		}
		ds.union(edge.Left, edge.Right)
		result.Edges = append(result.Edges, edge)
		result.TotalWeight = nextTotal
	}
	componentsByRoot := make(map[string][]string)
	for _, node := range nodes {
		root := ds.find(node)
		componentsByRoot[root] = append(componentsByRoot[root], node)
	}
	for _, component := range componentsByRoot {
		result.Components = append(result.Components, component)
	}
	sort.Slice(result.Components, func(i, j int) bool { return result.Components[i][0] < result.Components[j][0] })
	return result, nil
}
