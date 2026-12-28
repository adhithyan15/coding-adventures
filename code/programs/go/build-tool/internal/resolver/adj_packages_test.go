package resolver

import (
	"slices"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// An ADJ package's BUILD runs the Rust ADJ tooling, so it declares that crate,
// and any ADJ package it imports, with the ordinary "# build-tool: deps="
// comment. Whole-path adj names must survive that parser.
func TestAdjBuildToolDepsReachRustCratesAndAdjPackages(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/adj-lang-cli", Path: t.TempDir(), Language: "rust"},
		{
			Name:         "adj/facts/mathematics",
			Path:         t.TempDir(),
			Language:     "adj",
			BuildContent: "# build-tool: deps=rust/adj-lang-cli\n",
		},
		{
			Name:     "adj/facts/anatomy",
			Path:     t.TempDir(),
			Language: "adj",
			BuildContent: "# needs-toolchain: rust\n" +
				"# build-tool: deps=rust/adj-lang-cli,adj/facts/mathematics\n",
		},
	}

	graph, err := ResolveDependencies(packages)
	if err != nil {
		t.Fatal(err)
	}
	got, err := graph.Predecessors("adj/facts/anatomy")
	if err != nil {
		t.Fatal(err)
	}
	slices.Sort(got)
	want := []string{"adj/facts/mathematics", "rust/adj-lang-cli"}
	if !slices.Equal(got, want) {
		t.Fatalf("predecessors = %v, want %v", got, want)
	}
}
