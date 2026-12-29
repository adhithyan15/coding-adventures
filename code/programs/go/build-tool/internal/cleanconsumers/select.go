// Package cleanconsumers runs the BUILDs of a changed TypeScript package's
// consumers, each from a tree with no build output left in it (CI-S26).
//
// # The bug class
//
// In one workspace, BUILDs share a disk. If lib's BUILD leaves lib/dist
// behind, a consumer that forgot to build lib still finds it, and passes:
//
//	shared tree                          clean tree
//	-----------                          ----------
//	lib BUILD       writes lib/dist      git clean            removes lib/dist
//	consumer BUILD  finds lib/dist ✓     consumer BUILD       finds nothing ✗
//
// So the runner cleans before every consumer and runs that consumer's own
// BUILD only, never its TypeScript prerequisites'.
//
// This file chooses which consumers run; run.go runs them; git.go is the
// real cleaner; report.go writes the result. Everything that touches the
// host arrives through an interface.
package cleanconsumers

import (
	"crypto/sha256"
	"errors"
	"sort"
)

// TypeScript is the language whose packages are consumers here.
const TypeScript = "typescript"

// Package is one node of the dependency graph.
type Package struct {
	Name     string
	Dir      string // repository-relative, "/" separated
	Language string
	HasBuild bool
	Weight   float64 // expected seconds
}

// Workspace is the dependency graph of one checkout.
type Workspace struct {
	Packages   map[string]Package
	dependents map[string][]string
	requires   map[string][]string
}

// NewWorkspace indexes the graph. An edge {a, b} says b depends on a, as in
// the build tool's graph. Edges naming unknown packages are ignored.
func NewWorkspace(packages []Package, edges [][2]string) *Workspace {
	w := &Workspace{
		Packages:   map[string]Package{},
		dependents: map[string][]string{},
		requires:   map[string][]string{},
	}
	for _, pkg := range packages {
		w.Packages[pkg.Name] = pkg
	}
	seen := map[[2]string]bool{}
	for _, edge := range edges {
		_, from := w.Packages[edge[0]]
		_, to := w.Packages[edge[1]]
		if !from || !to || edge[0] == edge[1] || seen[edge] {
			continue
		}
		seen[edge] = true
		w.dependents[edge[0]] = append(w.dependents[edge[0]], edge[1])
		w.requires[edge[1]] = append(w.requires[edge[1]], edge[0])
	}
	for _, index := range []map[string][]string{w.dependents, w.requires} {
		for _, names := range index {
			sort.Strings(names)
		}
	}
	return w
}

// reach returns every package reachable from start, start excluded unless a
// cycle leads back to it, in post-order: a package comes after everything
// reachable from it.
func reach(start string, next map[string][]string) []string {
	var order []string
	seen := map[string]bool{start: true}
	var visit func(string)
	visit = func(name string) {
		for _, n := range next[name] {
			if !seen[n] {
				seen[n] = true
				visit(n)
				order = append(order, n)
			}
		}
	}
	visit(start)
	return order
}

// consumer reports whether a package can be run as a consumer.
func (w *Workspace) consumer(name string) bool {
	pkg, ok := w.Packages[name]
	return ok && pkg.HasBuild && pkg.Language == TypeScript
}

// Prerequisites returns the non-TypeScript packages with a BUILD that name
// needs, directly or not, ordered so that each follows its own
// prerequisites. They are the only BUILDs run before a consumer's own: a
// native or WebAssembly provider is not the bug class under test.
func (w *Workspace) Prerequisites(name string) []string {
	var providers []string
	for _, n := range reach(name, w.requires) {
		if pkg := w.Packages[n]; pkg.HasBuild && pkg.Language != TypeScript {
			providers = append(providers, n)
		}
	}
	return providers
}

// CleanPaths returns what must be emptied of build output before name runs:
// every directory that holds TypeScript packages, and the directory of each
// non-TypeScript package name needs. Sorted.
func (w *Workspace) CleanPaths(name string, typescriptRoots []string) []string {
	set := map[string]bool{}
	for _, root := range typescriptRoots {
		set[root] = true
	}
	for _, n := range reach(name, w.requires) {
		if pkg := w.Packages[n]; pkg.Language != TypeScript {
			set[pkg.Dir] = true
		}
	}
	paths := make([]string, 0, len(set))
	for p := range set {
		paths = append(paths, p)
	}
	sort.Strings(paths)
	return paths
}

// Options choose among the candidates.
type Options struct {
	All        bool    // every TypeScript BUILD with an in-repo dependency
	Seed       string  // orders the sample
	Cap        int     // most consumers in a sample; 0 means no limit
	Budget     float64 // most expected seconds in a sample; 0 means no limit
	ShardIndex int     // 1-based; 0 with ShardCount 0 means no sharding
	ShardCount int
}

// Selection is what will run.
type Selection struct {
	Candidates []string // every consumer that could have run, sorted
	Selected   []string // this run's, in run order
	Unsampled  []string // candidates left out by the cap or budget, sorted
}

// Select chooses the consumers of the triggered packages.
//
//	candidates  the triggered packages and their dependents, direct or not,
//	            that are TypeScript and have a BUILD (the walk goes through
//	            packages that have none)
//	always      each triggered package, and one consumer of each: a direct
//	            one if any has a BUILD
//	then        in sample order, while the cap and budget allow
//
// The sample order is sha256(seed, name), so one seed always picks the same
// set and another seed picks another. With All, the candidates are every
// TypeScript BUILD with an in-repo dependency and none is sampled out. A
// shard is applied last, so the shards of one selection partition it.
func Select(w *Workspace, triggered []string, o Options) (Selection, error) {
	if o.ShardCount < 0 || (o.ShardCount > 0 && (o.ShardIndex < 1 || o.ShardIndex > o.ShardCount)) {
		return Selection{}, errors.New(msgBadShard)
	}
	if o.Cap < 0 || !(o.Budget >= 0) {
		return Selection{}, errors.New(msgBadLimits)
	}
	set := map[string]bool{}
	if o.All {
		for name := range w.Packages {
			if w.consumer(name) && len(w.requires[name]) > 0 {
				set[name] = true
			}
		}
	} else {
		for _, root := range triggered {
			for _, name := range append(reach(root, w.dependents), root) {
				if w.consumer(name) {
					set[name] = true
				}
			}
		}
	}

	order := make([]string, 0, len(set))
	rank := map[string]string{}
	for name := range set {
		order = append(order, name)
		sum := sha256.Sum256([]byte(o.Seed + "\x00" + name))
		rank[name] = string(sum[:])
	}
	sort.Slice(order, func(i, j int) bool { return rank[order[i]] < rank[order[j]] })

	result := Selection{Candidates: append([]string(nil), order...)}
	sort.Strings(result.Candidates)

	chosen := map[string]bool{}
	var seconds float64
	take := func(name string) {
		if !chosen[name] {
			chosen[name] = true
			seconds += w.Packages[name].Weight
		}
	}
	if !o.All {
		roots := append([]string(nil), triggered...)
		sort.Strings(roots)
		for _, root := range roots {
			if set[root] {
				take(root)
			}
		}
		for _, root := range roots {
			if name := w.firstConsumer(root, order, chosen); name != "" {
				take(name)
			}
		}
		for _, name := range order {
			if chosen[name] {
				continue
			}
			if o.Cap > 0 && len(chosen) >= o.Cap {
				break
			}
			// A consumer too big for what is left does not stop a smaller
			// one further down from fitting.
			if o.Budget > 0 && seconds+w.Packages[name].Weight > o.Budget {
				continue
			}
			take(name)
		}
	}
	for _, name := range order {
		if o.All || chosen[name] {
			result.Selected = append(result.Selected, name)
		} else {
			result.Unsampled = append(result.Unsampled, name)
		}
	}
	sort.Strings(result.Unsampled)
	if o.ShardCount > 0 {
		var shard []string
		for i, name := range result.Selected {
			if i%o.ShardCount == o.ShardIndex-1 {
				shard = append(shard, name)
			}
		}
		result.Selected = shard
	}
	return result, nil
}

// firstConsumer returns the consumer of root that must join the selection,
// or "" when one is already chosen or there is none.
func (w *Workspace) firstConsumer(root string, order []string, chosen map[string]bool) string {
	all := map[string]bool{}
	for _, name := range reach(root, w.dependents) {
		all[name] = name != root
	}
	for name := range chosen {
		if all[name] {
			return ""
		}
	}
	direct := map[string]bool{}
	for _, name := range w.dependents[root] {
		direct[name] = true
	}
	for _, among := range []map[string]bool{direct, all} {
		for _, name := range order {
			if among[name] && name != root {
				return name
			}
		}
	}
	return ""
}
