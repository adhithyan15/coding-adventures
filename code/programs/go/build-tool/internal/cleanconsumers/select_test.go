package cleanconsumers

import (
	"fmt"
	"reflect"
	"slices"
	"sort"
	"testing"
)

func ts(name string) Package {
	return Package{Name: name, Dir: "code/packages/typescript/" + name, Language: TypeScript, HasBuild: true, Weight: 10}
}

func rust(name string) Package {
	return Package{Name: name, Dir: "code/packages/rust/" + name, Language: "rust", HasBuild: true, Weight: 10}
}

// chain: lib <- bare (no BUILD) <- far; lib <- near; wasm <- native <- lib;
// other <- unrelated.
func chain() *Workspace {
	bare := ts("bare")
	bare.HasBuild = false
	return NewWorkspace(
		[]Package{ts("lib"), bare, ts("far"), ts("near"), rust("native"), rust("wasm"), ts("other"), ts("unrelated")},
		[][2]string{{"lib", "bare"}, {"bare", "far"}, {"lib", "near"}, {"native", "lib"}, {"wasm", "native"},
			{"other", "unrelated"}, {"lib", "near"}, {"lib", "ghost"}, {"lib", "lib"}},
	)
}

func TestClosureGoesThroughPackagesWithoutBuild(t *testing.T) {
	got, err := Select(chain(), []string{"lib"}, Options{Seed: "1"})
	if err != nil {
		t.Fatal(err)
	}
	want := []string{"far", "lib", "near"}
	if !reflect.DeepEqual(got.Candidates, want) || len(got.Selected) != 3 || got.Unsampled != nil {
		t.Errorf("got %+v", got)
	}
}

func TestPrerequisitesAndCleanPaths(t *testing.T) {
	w := chain()
	if got := w.Prerequisites("far"); !reflect.DeepEqual(got, []string{"wasm", "native"}) {
		t.Errorf("prerequisites: %v", got)
	}
	got := w.CleanPaths("near", []string{"code/programs/typescript", "code/packages/typescript"})
	want := []string{"code/packages/rust/native", "code/packages/rust/wasm", "code/packages/typescript", "code/programs/typescript"}
	if !reflect.DeepEqual(got, want) {
		t.Errorf("paths: %v", got)
	}
}

func TestAll(t *testing.T) {
	got, err := Select(chain(), nil, Options{All: true, Seed: "1", Cap: 1, Budget: 1})
	if err != nil {
		t.Fatal(err)
	}
	// lib has an in-repo dependency; native is not TypeScript; bare has no BUILD.
	want := []string{"far", "lib", "near", "unrelated"}
	if !reflect.DeepEqual(got.Candidates, want) || len(got.Selected) != 4 {
		t.Errorf("got %+v", got)
	}
}

// wide is one library with n direct consumers and one consumer of the first.
func wide(n int) *Workspace {
	packages := []Package{ts("lib"), ts("second")}
	var edges [][2]string
	for i := range n {
		name := fmt.Sprintf("c%02d", i)
		packages = append(packages, ts(name))
		edges = append(edges, [2]string{"lib", name})
	}
	edges = append(edges, [2]string{"c00", "second"})
	return NewWorkspace(packages, edges)
}

func TestSampleIsDeterministicAndSeeded(t *testing.T) {
	pick := func(seed string) []string {
		got, err := Select(wide(40), []string{"lib"}, Options{Seed: seed, Cap: 5})
		if err != nil {
			t.Fatal(err)
		}
		if len(got.Selected) != 5 || len(got.Unsampled)+5 != len(got.Candidates) || len(got.Candidates) != 42 {
			t.Fatalf("got %+v", got)
		}
		if !slices.Contains(got.Selected, "lib") {
			t.Fatalf("triggered package left out: %v", got.Selected)
		}
		return got.Selected
	}
	if !reflect.DeepEqual(pick("7"), pick("7")) {
		t.Error("same seed, different sample")
	}
	if reflect.DeepEqual(pick("7"), pick("8")) {
		t.Error("different seeds, same sample")
	}
}

func TestMandatoryOutlivesCapAndBudget(t *testing.T) {
	got, err := Select(wide(10), []string{"lib", "c00", "absent"}, Options{Seed: "1", Cap: 1, Budget: 1})
	if err != nil {
		t.Fatal(err)
	}
	// lib, c00, and second (the one consumer of c00; c00 already serves lib).
	sorted := append([]string(nil), got.Selected...)
	sort.Strings(sorted)
	if !reflect.DeepEqual(sorted, []string{"c00", "lib", "second"}) {
		t.Errorf("got %v", sorted)
	}
}

func TestConsumerOfEachPrefersDirect(t *testing.T) {
	for _, seed := range []string{"1", "2", "3", "4", "5", "6"} {
		got, err := Select(wide(3), []string{"lib"}, Options{Seed: seed, Cap: 2})
		if err != nil {
			t.Fatal(err)
		}
		if slices.Contains(got.Selected, "second") {
			t.Errorf("seed %s took an indirect consumer: %v", seed, got.Selected)
		}
	}
	// No direct consumer can run, so an indirect one is taken.
	got, err := Select(chain(), []string{"native"}, Options{Seed: "1", Cap: 1})
	if err != nil || !reflect.DeepEqual(got.Selected, []string{"lib"}) {
		t.Errorf("got %v, %v", got.Selected, err)
	}
}

func TestBudgetSkipsWhatDoesNotFit(t *testing.T) {
	big := ts("big")
	big.Weight = 1000
	w := NewWorkspace([]Package{ts("lib"), ts("a"), ts("b"), ts("c"), big},
		[][2]string{{"lib", "a"}, {"lib", "b"}, {"lib", "c"}, {"lib", "big"}})
	for _, seed := range []string{"1", "2", "3", "4", "5", "6", "7", "8"} {
		got, err := Select(w, []string{"lib"}, Options{Seed: seed, Budget: 40})
		if err != nil {
			t.Fatal(err)
		}
		var seconds float64
		for _, name := range got.Selected {
			seconds += w.Packages[name].Weight
		}
		// The mandatory consumer may be the big one; otherwise all the small
		// ones fit and the big one does not.
		if slices.Contains(got.Selected, "big") {
			if len(got.Selected) != 2 {
				t.Errorf("seed %s: %v", seed, got.Selected)
			}
		} else if seconds != 40 {
			t.Errorf("seed %s: %v", seed, got.Selected)
		}
	}
}

func TestShardsPartition(t *testing.T) {
	whole, err := Select(wide(20), []string{"lib"}, Options{Seed: "1"})
	if err != nil {
		t.Fatal(err)
	}
	var joined []string
	for i := 1; i <= 4; i++ {
		part, err := Select(wide(20), []string{"lib"}, Options{Seed: "1", ShardIndex: i, ShardCount: 4})
		if err != nil {
			t.Fatal(err)
		}
		if len(part.Selected) < 5 || len(part.Selected) > 6 {
			t.Errorf("shard %d has %d", i, len(part.Selected))
		}
		joined = append(joined, part.Selected...)
	}
	all := append([]string(nil), whole.Selected...)
	sort.Strings(all)
	sort.Strings(joined)
	if !reflect.DeepEqual(all, joined) {
		t.Errorf("shards do not partition: %v", joined)
	}
}

func TestBadOptions(t *testing.T) {
	for _, o := range []Options{
		{ShardCount: 2}, {ShardCount: 2, ShardIndex: 3}, {ShardCount: -1}, {Cap: -1}, {Budget: -1},
	} {
		if _, err := Select(chain(), nil, o); err == nil {
			t.Errorf("accepted %+v", o)
		}
	}
}
