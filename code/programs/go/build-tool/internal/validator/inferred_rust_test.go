package validator

import (
	"os"
	"path/filepath"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/resolver"
)

// A crate that a package (or its prerequisite) builds itself needs no sibling
// reference in BUILD; a same-language prerequisite still does.
func TestInferredRustCratesNeedNoPrerequisiteReference(t *testing.T) {
	root := t.TempDir()
	pkg := func(language, name string, commands ...string) discovery.Package {
		dir := filepath.Join(root, "packages", language, name)
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
		return discovery.Package{Name: language + "/" + name, Language: language, Path: dir, BuildCommands: commands}
	}
	cargo := "cargo build --manifest-path ../../rust/Cargo.toml -p alpha"
	packages := []discovery.Package{
		pkg("rust", "alpha"),
		pkg("perl", "native", cargo),
		pkg("perl", "user", "cd ../native && cpanm ."),
	}
	graph, err := resolver.ResolveDependencies(packages)
	if err != nil {
		t.Fatal(err)
	}
	graph.AddEdge("perl/native", "perl/user")
	if err := ValidateBuildFiles(packages, graph); err != nil {
		t.Fatal(err)
	}
	// Negative control: dropping the reference to the Perl prerequisite is
	// still refused, and the refusal names it and not the crate.
	packages[2].BuildCommands = []string{"cpanm ."}
	err = ValidateBuildFiles(packages, graph)
	if err == nil || !strings.Contains(err.Error(), "perl/native") || strings.Contains(err.Error(), "rust/alpha") {
		t.Fatalf("got %v", err)
	}
}
