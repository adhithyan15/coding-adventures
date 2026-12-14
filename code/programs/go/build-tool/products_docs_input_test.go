package main

import (
	"os"
	"path/filepath"
	"reflect"
	"regexp"
	"strings"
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

// Drift guard: every code/specs/... or code/sites/... path that a product record
// or prose page names is something the render stage may read, so a change to it
// must schedule the site. Without this test a new page that quotes a new spec
// would deploy stale until someone remembered to extend productsDocsPaths.
//
// Paths inside the site's own package root are excluded: those select the site
// as a package, not as a repository-input consumer. Directories (no file
// extension) are excluded too: records name them as evidence, and the site
// never reads their contents.
func TestProductsDataPathsAreRepositoryInputs(t *testing.T) {
	root := filepath.Join("..", "..", "..", "sites", "products", "data")
	var files []string
	for _, pattern := range []string{"*.product", filepath.Join("pages", "*.page")} {
		matches, err := filepath.Glob(filepath.Join(root, pattern))
		if err != nil {
			t.Fatal(err)
		}
		files = append(files, matches...)
	}
	if len(files) == 0 {
		t.Fatal("no product or page files found; the test is looking in the wrong place")
	}
	ref := regexp.MustCompile(`code/(?:specs|sites)/[A-Za-z0-9._/-]+`)
	for _, file := range files {
		body, err := os.ReadFile(file)
		if err != nil {
			t.Fatal(err)
		}
		for _, path := range ref.FindAllString(string(body), -1) {
			path = strings.TrimRight(path, ".-/")
			if strings.HasPrefix(path, "code/sites/products/") || path == "code/sites/products" {
				continue
			}
			if filepath.Ext(path) == "" {
				continue
			}
			if !isProductsDocsInput(path) {
				t.Errorf("%s names %q, which is not a products repository input; add it to productsDocsPaths", filepath.Base(file), path)
			}
		}
	}
}

// The Nibble-4 product cites these exact specifications in its evidence and
// prose. Keep them as explicit positives so a new product reference cannot
// silently outgrow the products docs input list.
func TestIngotAndHNLSpecsAreProductsRepositoryInputs(t *testing.T) {
	paths := []string{
		"code/specs/PF46d-ingot-4-top-level.md",
		"code/specs/ISA-ingot4-step-model.md",
		"code/specs/hnl-flat-format.md",
		"code/specs/hnl-verilog.md",
	}
	for _, path := range paths {
		if !isProductsDocsInput(path) {
			t.Errorf("product-referenced document %q is not a products repository input", path)
		}
	}
	if isProductsDocsInput(paths[0] + ".bak") {
		t.Errorf("nonexistent lookalike document must not be a products repository input")
	}
}

// withProductsConsumer adds the products site to an expected consumer set when
// the path is one of its inputs. Several specs and data files are both another
// package's input and evidence the products site links, so both are selected.
func withProductsConsumer(path string, want map[string]bool) map[string]bool {
	out := map[string]bool{}
	for k, v := range want {
		out[k] = v
	}
	if isProductsDocsInput(path) {
		out["unknown/products"] = true
	}
	return out
}
