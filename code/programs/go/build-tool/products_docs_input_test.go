package main

import (
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// A change to a docs source, a manifest or a CLI spec must schedule the
// products site (and nothing that depends on it); an unrelated file must not.
func TestProductsDocsInputsSelectProductsSite(t *testing.T) {
	packages := []discovery.Package{
		{Name: "unknown/products", Language: "unknown"},
		{Name: "unknown/landing-page", Language: "unknown"},
		{Name: "unknown/blog", Language: "unknown"},
	}
	selects := map[string]bool{
		"code/specs/cli-builder-spec.md":                    true,
		"code/specs/FM03-forme-orchestrator.md":             true,
		"code/specs/DOC00-docs-vision.md":                   true,
		"code/sites/blog/README.md":                         true,
		"code/sites/data/portfolio-stats.json":              true,
		"code/sites/data/portfolio-packages.json":           true,
		"code/sites/data/portfolio-packages.json.bak":       false,
		"code/packages/go/cli-builder/README.md":            true,
		"code/packages/elixir/cli_builder/README.md":        true,
		"code/packages/typescript/forme-stage/README.md":    true,
		"code/sites/blog/forme.config.ts":                   true,
		"code/programs/go/unix-tools/cat.json":              false, // counted at build time, not declared (see the file comment)
		"code/programs/rust/closurec/Cargo.toml":            false,
		"code/specs/FM10-something-new.md":                  false,
		"code/programs/rust/closurec/src/main.rs":           false,
		"code/packages/typescript/forme-stage/src/index.ts": false,
		"code/packages/typescript/other-package/README.md":  false,
		"code/sites/data/portfolio-activity.json.bak":       false,
		"docs/specs/cli-builder-spec.md":                    false,
		"code\\specs\\cli-builder-spec.md":                  false,
	}
	for path, want := range selects {
		got, err := repositoryInputConsumersForChange([]string{path}, packages, "all")
		if err != nil {
			t.Fatal(err)
		}
		if hit := got["unknown/products"]; hit != want {
			t.Errorf("%q: selects products site = %v, want %v", path, hit, want)
		}
		if got["unknown/blog"] {
			t.Errorf("%q must not select the blog", path)
		}
	}
	got, err := repositoryInputConsumersForChange([]string{"code/specs/cli-builder-spec.md"}, packages, "all")
	if err != nil {
		t.Fatal(err)
	}
	if want := map[string]bool{"unknown/products": true}; !reflect.DeepEqual(got, want) {
		t.Fatalf("got %v, want %v", got, want)
	}
}

// Every exact path the row declares is accepted by its own predicate.
func TestProductsDocsPathsAreAccepted(t *testing.T) {
	for _, p := range productsDocsPaths {
		if !isProductsDocsInput(p) {
			t.Errorf("declared path %q is not matched by its predicate", p)
		}
	}
}
