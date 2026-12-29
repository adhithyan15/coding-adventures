package resolver

import (
	"encoding/base64"
	"encoding/json"
	"errors"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"strings"
	"testing"
	"time"

	directedgraph "github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// makeFixture creates a temporary directory tree and returns its root path.
func makeFixture(t *testing.T, tree map[string]string) string {
	t.Helper()
	root := t.TempDir()
	for relPath, content := range tree {
		absPath := filepath.Join(root, filepath.FromSlash(relPath))
		if err := os.MkdirAll(filepath.Dir(absPath), 0755); err != nil {
			t.Fatal(err)
		}
		if err := os.WriteFile(absPath, []byte(content), 0644); err != nil {
			t.Fatal(err)
		}
	}
	return root
}

func mustResolveDependencies(t *testing.T, packages []discovery.Package) *directedgraph.Graph {
	t.Helper()
	graph, err := ResolveDependencies(packages)
	if err != nil {
		t.Fatalf("ResolveDependencies returned an unexpected error: %v", err)
	}
	return graph
}

type resolutionFixture struct {
	Input struct {
		Options struct {
			Language string `json:"language"`
		} `json:"options"`
	} `json:"input"`
	Workspace struct {
		Files []struct {
			Path          string `json:"path"`
			ContentUTF8   string `json:"content_utf8"`
			ContentBase64 string `json:"content_base64"`
		} `json:"files"`
	} `json:"workspace"`
	Expected struct {
		Outcome string `json:"outcome"`
		Result  struct {
			Edges [][]string `json:"edges"`
		} `json:"result"`
		Diagnostics []struct {
			Code    string `json:"code"`
			Path    string `json:"path"`
			Package string `json:"package"`
			Details struct {
				Encoding string `json:"encoding"`
			} `json:"details"`
		} `json:"diagnostics"`
	} `json:"expected"`
}

func loadResolutionFixture(t *testing.T, name string) resolutionFixture {
	t.Helper()
	_, sourceFile, _, ok := runtime.Caller(0)
	if !ok {
		t.Fatal("could not locate resolver test source")
	}
	fixturePath := filepath.Join(
		filepath.Dir(sourceFile),
		"..", "..", "..", "..", "..",
		"specs", "fixtures", "build-tool-v1", "cases", name,
	)
	data, err := os.ReadFile(fixturePath)
	if err != nil {
		t.Fatalf("read shared fixture %s: %v", name, err)
	}
	var fixture resolutionFixture
	if err := json.Unmarshal(data, &fixture); err != nil {
		t.Fatalf("decode shared fixture %s: %v", name, err)
	}
	return fixture
}

func materializeResolutionFixture(
	t *testing.T,
	fixture resolutionFixture,
) (string, []discovery.Package) {
	t.Helper()
	root := t.TempDir()
	packages := make([]discovery.Package, 0)
	seenPackages := make(map[string]bool)
	for _, file := range fixture.Workspace.Files {
		var data []byte
		var err error
		if file.ContentBase64 != "" {
			data, err = base64.StdEncoding.DecodeString(file.ContentBase64)
			if err != nil {
				t.Fatalf("decode %s: %v", file.Path, err)
			}
		} else {
			data = []byte(file.ContentUTF8)
		}
		absolutePath := filepath.Join(root, filepath.FromSlash(file.Path))
		if err := os.MkdirAll(filepath.Dir(absolutePath), 0755); err != nil {
			t.Fatalf("create fixture directory for %s: %v", file.Path, err)
		}
		if err := os.WriteFile(absolutePath, data, 0644); err != nil {
			t.Fatalf("write fixture file %s: %v", file.Path, err)
		}

		segments := strings.Split(filepath.ToSlash(file.Path), "/")
		if filepath.Base(absolutePath) != "BUILD" || len(segments) != 5 {
			continue
		}
		packageName := segments[2] + "/" + segments[3]
		if segments[1] == "programs" {
			packageName = segments[2] + "/programs/" + segments[3]
		}
		if seenPackages[packageName] {
			continue
		}
		seenPackages[packageName] = true
		packages = append(packages, discovery.Package{
			Name:         packageName,
			Path:         filepath.Join(root, filepath.FromSlash(strings.Join(segments[:4], "/"))),
			Language:     segments[2],
			BuildContent: string(data),
		})
	}
	return root, packages
}

func TestSharedResolutionConformanceFixtures(t *testing.T) {
	for _, name := range []string{
		"resolution-ecosystem-scoped-aliases.json",
		"resolution-build-deps-comment.json",
		"resolution-lua-utf8.json",
		"resolution-lua-invalid-utf8.json",
	} {
		t.Run(name, func(t *testing.T) {
			fixture := loadResolutionFixture(t, name)
			root, packages := materializeResolutionFixture(t, fixture)
			graph, err := ResolveDependencies(packages)

			if fixture.Expected.Outcome == "ok" {
				if err != nil {
					t.Fatalf("ResolveDependencies returned an unexpected error: %v", err)
				}
				edges := graph.Edges()
				if len(edges) != len(fixture.Expected.Result.Edges) {
					t.Fatalf("dependency edge count = %d, want %d: %v", len(edges), len(fixture.Expected.Result.Edges), edges)
				}
				for _, edge := range fixture.Expected.Result.Edges {
					if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
						t.Fatalf("missing expected dependency edge %v in %v", edge, edges)
					}
				}
				return
			}

			if err == nil {
				t.Fatal("expected invalid UTF-8 metadata to fail closed")
			}
			var encodingError *MetadataEncodingError
			if !errors.As(err, &encodingError) {
				t.Fatalf("expected MetadataEncodingError, got %T: %v", err, err)
			}
			diagnostic := fixture.Expected.Diagnostics[0]
			if encodingError.Code != diagnostic.Code ||
				encodingError.Package != diagnostic.Package ||
				encodingError.Manifest != diagnostic.Path ||
				encodingError.Encoding != diagnostic.Details.Encoding {
				t.Fatalf("metadata diagnostic mismatch: got %#v, want %#v", encodingError, diagnostic)
			}
			if strings.Contains(encodingError.Error(), root) {
				t.Fatalf("metadata diagnostic leaked fixture host path: %s", encodingError)
			}
		})
	}
}

func TestRepositoryManifestPathUsesFinalCanonicalBoundary(t *testing.T) {
	hostPath := filepath.Join(
		"C:", "private", "code", "checkout", "code", "packages", "lua", "pkg", "pkg.rockspec",
	)
	want := "code/packages/lua/pkg/pkg.rockspec"
	if got := repositoryManifestPath(hostPath); got != want {
		t.Fatalf("repositoryManifestPath(%q) = %q, want %q", hostPath, got, want)
	}
}

// ---------------------------------------------------------------------------
// Tests for Python dependency parsing
// ---------------------------------------------------------------------------

func TestParsePythonDepsInline(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg-a/pyproject.toml": `[project]
name = "coding-adventures-pkg-a"
version = "0.1.0"
dependencies = ["coding-adventures-pkg-b", "coding-adventures-pkg-c"]
`,
		"pkg-b/pyproject.toml": `[project]
name = "coding-adventures-pkg-b"
version = "0.1.0"
dependencies = []
`,
		"pkg-c/pyproject.toml": `[project]
name = "coding-adventures-pkg-c"
version = "0.1.0"
dependencies = []
`,
	})

	packages := []discovery.Package{
		{Name: "python/pkg-a", Path: filepath.Join(root, "pkg-a"), Language: "python"},
		{Name: "python/pkg-b", Path: filepath.Join(root, "pkg-b"), Language: "python"},
		{Name: "python/pkg-c", Path: filepath.Join(root, "pkg-c"), Language: "python"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parsePythonDeps(packages[0], known)

	if len(deps) != 2 {
		t.Fatalf("expected 2 deps, got %d: %v", len(deps), deps)
	}
}

func TestParsePythonDepsMultiline(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg-a/pyproject.toml": `[project]
name = "coding-adventures-pkg-a"
version = "0.1.0"
dependencies = [
    "coding-adventures-pkg-b>=0.1.0",
    "coding-adventures-pkg-c",
]
`,
		"pkg-b/pyproject.toml": `[project]
name = "coding-adventures-pkg-b"
`,
		"pkg-c/pyproject.toml": `[project]
name = "coding-adventures-pkg-c"
`,
	})

	packages := []discovery.Package{
		{Name: "python/pkg-a", Path: filepath.Join(root, "pkg-a"), Language: "python"},
		{Name: "python/pkg-b", Path: filepath.Join(root, "pkg-b"), Language: "python"},
		{Name: "python/pkg-c", Path: filepath.Join(root, "pkg-c"), Language: "python"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parsePythonDeps(packages[0], known)

	if len(deps) != 2 {
		t.Fatalf("expected 2 deps, got %d: %v", len(deps), deps)
	}
}

func TestParsePythonDepsNoPyproject(t *testing.T) {
	root := t.TempDir()
	pkg := discovery.Package{Name: "python/pkg-x", Path: root, Language: "python"}
	deps := diskManifests().parsePythonDeps(pkg, map[string]string{})
	if len(deps) != 0 {
		t.Fatalf("expected 0 deps, got %d", len(deps))
	}
}

func TestParsePythonDepsExternalSkipped(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg-a/pyproject.toml": `[project]
name = "coding-adventures-pkg-a"
dependencies = ["requests", "flask"]
`,
	})

	pkg := discovery.Package{Name: "python/pkg-a", Path: filepath.Join(root, "pkg-a"), Language: "python"}
	deps := diskManifests().parsePythonDeps(pkg, map[string]string{})
	if len(deps) != 0 {
		t.Fatalf("expected external deps to be skipped, got %d", len(deps))
	}
}

// ---------------------------------------------------------------------------
// Tests for Ruby dependency parsing
// ---------------------------------------------------------------------------

func TestParseRubyDeps(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"lib-foo/lib_foo.gemspec": `Gem::Specification.new do |spec|
  spec.name = "coding_adventures_lib_foo"
  spec.add_dependency 'coding_adventures_lib_bar'
  spec.add_runtime_dependency("coding_adventures_lib_baz")
  spec.add_development_dependency "coding_adventures_lib_dev"
end
`,
	})

	packages := []discovery.Package{
		{Name: "ruby/lib-foo", Path: filepath.Join(root, "lib-foo"), Language: "ruby"},
		{Name: "ruby/lib_bar", Path: filepath.Join(root, "lib_bar"), Language: "ruby"},
		{Name: "ruby/lib_baz", Path: filepath.Join(root, "lib_baz"), Language: "ruby"},
		{Name: "ruby/lib_dev", Path: filepath.Join(root, "lib_dev"), Language: "ruby"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parseRubyDeps(packages[0], known)

	if len(deps) != 2 {
		t.Fatalf("expected 2 deps, got %d: %v", len(deps), deps)
	}
}

func TestRubyResolutionConformanceFixture(t *testing.T) {
	fixture := loadResolutionFixture(t, "resolution-ruby-field-aware.json")
	_, packages := materializeResolutionFixture(t, fixture)
	graph := mustResolveDependencies(t, packages)

	edges := graph.Edges()
	if len(edges) != len(fixture.Expected.Result.Edges) {
		t.Fatalf("dependency edge count = %d, want %d: %v", len(edges), len(fixture.Expected.Result.Edges), edges)
	}
	for _, edge := range fixture.Expected.Result.Edges {
		if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
			t.Fatalf("missing expected dependency edge %v in %v", edge, edges)
		}
	}
}

func TestParseRubyDepsNoGemspec(t *testing.T) {
	root := t.TempDir()
	pkg := discovery.Package{Name: "ruby/lib-x", Path: root, Language: "ruby"}
	deps := diskManifests().parseRubyDeps(pkg, map[string]string{})
	if len(deps) != 0 {
		t.Fatalf("expected 0 deps, got %d", len(deps))
	}
}

// ---------------------------------------------------------------------------
// Tests for Go dependency parsing
// ---------------------------------------------------------------------------

func TestParseGoDepsRequireBlock(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"app/go.mod": `module github.com/adhithyan15/coding-adventures/code/programs/go/app

go 1.26

require (
	github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph v0.0.0
	github.com/adhithyan15/coding-adventures/code/packages/go/other-lib v0.0.0
)
`,
		"directed-graph/go.mod": `module github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph

go 1.26
`,
		"other-lib/go.mod": `module github.com/adhithyan15/coding-adventures/code/packages/go/other-lib

go 1.26
`,
	})

	packages := []discovery.Package{
		{Name: "go/app", Path: filepath.Join(root, "app"), Language: "go"},
		{Name: "go/directed-graph", Path: filepath.Join(root, "directed-graph"), Language: "go"},
		{Name: "go/other-lib", Path: filepath.Join(root, "other-lib"), Language: "go"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parseGoDeps(packages[0], known)

	if len(deps) != 2 {
		t.Fatalf("expected 2 deps, got %d: %v", len(deps), deps)
	}
}

func TestParseGoDepsNoGoMod(t *testing.T) {
	root := t.TempDir()
	pkg := discovery.Package{Name: "go/lib-x", Path: root, Language: "go"}
	deps := diskManifests().parseGoDeps(pkg, map[string]string{})
	if len(deps) != 0 {
		t.Fatalf("expected 0 deps, got %d", len(deps))
	}
}

func TestGoResolutionConformanceFixture(t *testing.T) {
	fixture := loadResolutionFixture(t, "resolution-go-field-aware.json")
	_, packages := materializeResolutionFixture(t, fixture)
	graph := mustResolveDependencies(t, packages)

	edges := graph.Edges()
	if len(edges) != len(fixture.Expected.Result.Edges) {
		t.Fatalf("dependency edge count = %d, want %d: %v", len(edges), len(fixture.Expected.Result.Edges), edges)
	}
	for _, edge := range fixture.Expected.Result.Edges {
		if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
			t.Fatalf("missing expected dependency edge %v in %v", edge, edges)
		}
	}
}

func TestElixirResolutionConformanceFixture(t *testing.T) {
	fixture := loadResolutionFixture(t, "resolution-elixir-field-aware.json")
	_, packages := materializeResolutionFixture(t, fixture)
	graph := mustResolveDependencies(t, packages)

	edges := graph.Edges()
	if len(edges) != len(fixture.Expected.Result.Edges) {
		t.Fatalf("dependency edge count = %d, want %d: %v", len(edges), len(fixture.Expected.Result.Edges), edges)
	}
	for _, edge := range fixture.Expected.Result.Edges {
		if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
			t.Fatalf("missing expected dependency edge %v in %v", edge, edges)
		}
	}
}

func TestDartResolutionConformanceFixture(t *testing.T) {
	fixture := loadResolutionFixture(t, "resolution-dart-field-aware.json")
	_, packages := materializeResolutionFixture(t, fixture)
	graph := mustResolveDependencies(t, packages)

	edges := graph.Edges()
	if len(edges) != len(fixture.Expected.Result.Edges) {
		t.Fatalf("dependency edge count = %d, want %d: %v", len(edges), len(fixture.Expected.Result.Edges), edges)
	}
	for _, edge := range fixture.Expected.Result.Edges {
		if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
			t.Fatalf("missing expected dependency edge %v in %v", edge, edges)
		}
	}
}

func TestGradleResolutionConformanceFixtures(t *testing.T) {
	for _, name := range []string{
		"resolution-gradle-java-field-aware.json",
		"resolution-gradle-kotlin-field-aware.json",
	} {
		t.Run(name, func(t *testing.T) {
			fixture := loadResolutionFixture(t, name)
			_, packages := materializeResolutionFixture(t, fixture)
			graph := mustResolveDependencies(t, packages)

			edges := graph.Edges()
			if len(edges) != len(fixture.Expected.Result.Edges) {
				t.Fatalf("dependency edge count = %d, want %d: %v", len(edges), len(fixture.Expected.Result.Edges), edges)
			}
			for _, edge := range fixture.Expected.Result.Edges {
				if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
					t.Fatalf("missing expected dependency edge %v in %v", edge, edges)
				}
			}
		})
	}
}

func TestHaskellResolutionConformanceFixture(t *testing.T) {
	fixture := loadResolutionFixture(t, "resolution-haskell-field-aware.json")
	_, packages := materializeResolutionFixture(t, fixture)
	graph := mustResolveDependencies(t, packages)

	edges := graph.Edges()
	if len(edges) != len(fixture.Expected.Result.Edges) {
		t.Fatalf("dependency edge count = %d, want %d: %v", len(edges), len(fixture.Expected.Result.Edges), edges)
	}
	for _, edge := range fixture.Expected.Result.Edges {
		if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
			t.Fatalf("missing expected dependency edge %v in %v", edge, edges)
		}
	}
}

func TestDotnetResolutionConformanceFixtures(t *testing.T) {
	for _, name := range []string{
		"resolution-dotnet-csharp-field-aware.json",
		"resolution-dotnet-cross-language-field-aware.json",
		"resolution-dotnet-fsharp-field-aware.json",
	} {
		t.Run(name, func(t *testing.T) {
			fixture := loadResolutionFixture(t, name)
			_, packages := materializeResolutionFixture(t, fixture)
			language := fixture.Input.Options.Language
			if language != "all" {
				filtered := packages[:0]
				for _, pkg := range packages {
					if pkg.Language == language {
						filtered = append(filtered, pkg)
					}
				}
				packages = filtered
			}
			graph := mustResolveDependencies(t, packages)

			edges := graph.Edges()
			if len(edges) != len(fixture.Expected.Result.Edges) {
				t.Fatalf("dependency edge count = %d, want %d: %v", len(edges), len(fixture.Expected.Result.Edges), edges)
			}
			for _, edge := range fixture.Expected.Result.Edges {
				if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
					t.Fatalf("missing expected dependency edge %v in %v", edge, edges)
				}
			}
		})
	}
}

// ---------------------------------------------------------------------------
// Tests for Swift dependency parsing
// ---------------------------------------------------------------------------

func TestParseSwiftDepsSupportsNestedPackagePaths(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"programs/hash-breaker/Package.swift": `import PackageDescription

let package = Package(
    name: "HashBreaker",
    dependencies: [
        .package(path: "../../../packages/swift/md5"),
    ]
)
`,
		"packages/md5/Package.swift": `import PackageDescription

let package = Package(name: "md5")
`,
	})

	packages := []discovery.Package{
		{Name: "swift/programs/hash-breaker", Path: filepath.Join(root, "programs/hash-breaker"), Language: "swift"},
		{Name: "swift/md5", Path: filepath.Join(root, "packages/md5"), Language: "swift"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parseSwiftDeps(packages[0], known)

	if len(deps) != 1 || deps[0] != "swift/md5" {
		t.Fatalf("expected swift/md5 dependency, got %v", deps)
	}
}

func TestSwiftResolutionConformanceFixture(t *testing.T) {
	fixture := loadResolutionFixture(t, "resolution-swift-field-aware.json")
	_, packages := materializeResolutionFixture(t, fixture)
	graph := mustResolveDependencies(t, packages)

	edges := graph.Edges()
	if len(edges) != len(fixture.Expected.Result.Edges) {
		t.Fatalf("dependency edge count = %d, want %d: %v", len(edges), len(fixture.Expected.Result.Edges), edges)
	}
	for _, edge := range fixture.Expected.Result.Edges {
		if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
			t.Fatalf("missing expected dependency edge %v in %v", edge, edges)
		}
	}
}

func TestResolveDependenciesWasmCanReferenceRustCrate(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"wasm-graph/Cargo.toml": `[package]
name = "graph-wasm"

[dependencies]
graph = { path = "../../rust/graph" }
`,
		"rust-graph/Cargo.toml": `[package]
name = "graph"
`,
	})

	packages := []discovery.Package{
		{Name: "wasm/graph", Path: filepath.Join(root, "wasm-graph"), Language: "wasm"},
		{Name: "rust/graph", Path: filepath.Join(root, "rust-graph"), Language: "rust"},
	}

	graph := mustResolveDependencies(t, packages)
	if !graph.HasEdge("rust/graph", "wasm/graph") {
		t.Fatalf("expected rust/graph -> wasm/graph edge, got %v", graph.Edges())
	}
}

func TestResolveDependenciesUsesBuildToolDepsComments(t *testing.T) {
	packages := []discovery.Package{
		{
			Name:         "swift/PaintVmDirect2DNative",
			Path:         filepath.Join(testRoot, "repo", "code", "packages", "swift", "PaintVmDirect2DNative"),
			Language:     "swift",
			BuildContent: "# build-tool: deps=rust/paint-vm-direct2d-c\nswift test\n",
		},
		{
			Name:     "rust/paint-vm-direct2d-c",
			Path:     filepath.Join(testRoot, "repo", "code", "packages", "rust", "paint-vm-direct2d-c"),
			Language: "rust",
		},
	}

	graph := mustResolveDependencies(t, packages)
	if !graph.HasEdge("rust/paint-vm-direct2d-c", "swift/PaintVmDirect2DNative") {
		t.Fatalf("expected build-tool deps comment to add Rust prerequisite, got %v", graph.Edges())
	}
}

func TestResolveDependenciesWasmPrefersRustOnSharedBasename(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"wasm-avl-tree/Cargo.toml": `[package]
name = "avl-tree-wasm"

[dependencies]
avl-tree = { path = "../../rust/avl-tree" }
`,
		"rust-avl-tree/Cargo.toml": `[package]
name = "avl-tree"
`,
	})

	packages := []discovery.Package{
		{Name: "wasm/avl-tree", Path: filepath.Join(root, "wasm-avl-tree"), Language: "wasm"},
		{Name: "rust/avl-tree", Path: filepath.Join(root, "rust-avl-tree"), Language: "rust"},
	}

	graph := mustResolveDependencies(t, packages)
	if graph.HasEdge("wasm/avl-tree", "wasm/avl-tree") {
		t.Fatalf("did not expect wasm self-loop, got %v", graph.Edges())
	}
	if !graph.HasEdge("rust/avl-tree", "wasm/avl-tree") {
		t.Fatalf("expected rust/avl-tree -> wasm/avl-tree edge, got %v", graph.Edges())
	}
}

func TestBuildKnownNamesForLanguageWasmDoesNotClaimBareRustCrateNames(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"wasm-avl-tree/Cargo.toml": `[package]
name = "avl-tree-wasm"
`,
	})

	packages := []discovery.Package{
		{Name: "wasm/avl-tree", Path: filepath.Join(root, "wasm-avl-tree"), Language: "wasm"},
	}

	known := diskManifests().buildKnownNamesForLanguage(packages, "wasm")
	if _, ok := known["avl-tree"]; ok {
		t.Fatalf("did not expect wasm scope to claim bare rust crate name avl-tree: %v", known)
	}
	if got := known["avl-tree-wasm"]; got != "wasm/avl-tree" {
		t.Fatalf("expected avl-tree-wasm -> wasm/avl-tree, got %q", got)
	}
}

func TestResolveDependenciesConsumesOCamlFieldAwareFixture(t *testing.T) {
	fixture := loadResolutionFixture(t, "resolution-ocaml-field-aware.json")
	root, packages := materializeResolutionFixture(t, fixture)
	_ = root
	graph := mustResolveDependencies(t, packages)

	for _, edge := range fixture.Expected.Result.Edges {
		if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
			t.Fatalf("expected OCaml edge %v", edge)
		}
	}
	if graph.HasEdge("ocaml/alpha", "ocaml/alpha") {
		t.Fatal("OCaml self references must not create a self-edge")
	}
	if graph.HasEdge("ocaml/gamma", "ocaml/alpha") {
		t.Fatal("comments, prose, build fields, and Dune strings must not create edges")
	}
	if graph.HasEdge("ocaml/beta", "ocaml/ambiguous") || graph.HasEdge("ocaml/delta", "ocaml/ambiguous") {
		t.Fatal("multiple root opam manifests must contribute no dependency edges")
	}
}

func TestOpamDependencyNamesIgnoresQuotedConstraintValues(t *testing.T) {
	got := opamDependencyNames(`
  "coding-adventures-alpha" {>= "0.1.0" & os = "linux"}
  ("coding-adventures-beta" | "coding-adventures-gamma")
`)
	want := []string{"coding-adventures-alpha", "coding-adventures-beta", "coding-adventures-gamma"}
	if strings.Join(got, ",") != strings.Join(want, ",") {
		t.Fatalf("opam dependency names = %v, want %v", got, want)
	}
}

func TestResolveDependenciesOCamlPrefersPackageAliasOverProgram(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"packages/ocaml/graph/coding-adventures-graph.opam": "opam-version: \"2.0\"\nname: \"coding-adventures-graph\"\n",
		"programs/ocaml/graph/coding-adventures-graph.opam": "opam-version: \"2.0\"\nname: \"coding-adventures-graph\"\n",
		"programs/ocaml/app/coding-adventures-app.opam":     "opam-version: \"2.0\"\nname: \"coding-adventures-app\"\ndepends: [\"coding-adventures-graph\"]\n",
	})
	packages := []discovery.Package{
		{Name: "ocaml/graph", Path: filepath.Join(root, "packages", "ocaml", "graph"), Language: "ocaml"},
		{Name: "ocaml/programs/graph", Path: filepath.Join(root, "programs", "ocaml", "graph"), Language: "ocaml"},
		{Name: "ocaml/programs/app", Path: filepath.Join(root, "programs", "ocaml", "app"), Language: "ocaml"},
	}
	graph := mustResolveDependencies(t, packages)
	if !graph.HasEdge("ocaml/graph", "ocaml/programs/app") {
		t.Fatal("package alias should be authoritative over same-named OCaml program")
	}
	if graph.HasEdge("ocaml/programs/graph", "ocaml/programs/app") {
		t.Fatal("same-named OCaml program must not shadow the package alias")
	}
}

func TestResolveDependenciesOCamlRejectsAmbiguousPackageAlias(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"first/first.opam":   "opam-version: \"2.0\"\nname: \"shared-name\"\n",
		"second/second.opam": "opam-version: \"2.0\"\nname: \"shared-name\"\n",
		"app/app.opam":       "opam-version: \"2.0\"\nname: \"app\"\ndepends: [\"shared-name\"]\n",
	})
	packages := []discovery.Package{
		{Name: "ocaml/first", Path: filepath.Join(root, "first"), Language: "ocaml"},
		{Name: "ocaml/second", Path: filepath.Join(root, "second"), Language: "ocaml"},
		{Name: "ocaml/app", Path: filepath.Join(root, "app"), Language: "ocaml"},
	}
	graph := mustResolveDependencies(t, packages)
	if graph.HasEdge("ocaml/first", "ocaml/app") || graph.HasEdge("ocaml/second", "ocaml/app") {
		t.Fatalf("ambiguous OCaml package alias must not resolve, got %v", graph.Edges())
	}
}

func TestResolveDependenciesDotnetScopeSupportsCrossLanguageProjectReferences(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"csharp-graph/CodingAdventures.Graph.csproj": `<Project Sdk="Microsoft.NET.Sdk">
  <ItemGroup>
    <ProjectReference Include="../fsharp-helpers/CodingAdventures.Helpers.fsproj" />
  </ItemGroup>
</Project>
`,
		"fsharp-helpers/CodingAdventures.Helpers.fsproj": `<Project Sdk="Microsoft.NET.Sdk">
</Project>
`,
	})

	packages := []discovery.Package{
		{Name: "csharp/graph", Path: filepath.Join(root, "csharp-graph"), Language: "csharp"},
		{Name: "fsharp/helpers", Path: filepath.Join(root, "fsharp-helpers"), Language: "fsharp"},
	}

	graph := mustResolveDependencies(t, packages)
	if !graph.HasEdge("fsharp/helpers", "csharp/graph") {
		t.Fatalf("expected fsharp/helpers -> csharp/graph edge, got %v", graph.Edges())
	}
}

func TestResolveDependenciesDotnetPrefersSameLanguageOnSharedBasename(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"csharp/graph/CodingAdventures.Graph.csproj": `<Project Sdk="Microsoft.NET.Sdk">
  <ItemGroup>
    <ProjectReference Include="../bitset/CodingAdventures.Bitset.csproj" />
  </ItemGroup>
</Project>
`,
		"csharp/bitset/CodingAdventures.Bitset.csproj": `<Project Sdk="Microsoft.NET.Sdk">
</Project>
`,
		"fsharp/bitset/CodingAdventures.Bitset.fsproj": `<Project Sdk="Microsoft.NET.Sdk">
</Project>
`,
	})

	packages := []discovery.Package{
		{Name: "csharp/graph", Path: filepath.Join(root, "csharp", "graph"), Language: "csharp"},
		{Name: "csharp/bitset", Path: filepath.Join(root, "csharp", "bitset"), Language: "csharp"},
		{Name: "fsharp/bitset", Path: filepath.Join(root, "fsharp", "bitset"), Language: "fsharp"},
	}

	graph := mustResolveDependencies(t, packages)
	if !graph.HasEdge("csharp/bitset", "csharp/graph") {
		t.Fatalf("expected csharp/bitset -> csharp/graph edge, got %v", graph.Edges())
	}
	if graph.HasEdge("fsharp/bitset", "csharp/graph") {
		t.Fatalf("did not expect fsharp/bitset -> csharp/graph edge, got %v", graph.Edges())
	}
}

func TestParseHaskellDepsSupportsPlainAndPrefixedNames(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"build-tool/build-tool.cabal": `cabal-version: 3.0
name:          build-tool
version:       0.1.0

library
    exposed-modules:  BuildTool
    build-depends:    base >=4.14
                    , logic-gates >=0.1 && <0.2
                    , coding-adventures-bitset

test-suite spec
    type:             exitcode-stdio-1.0
    main-is:          Spec.hs
    build-depends:    base >=4.14
                    , build-tool
                    , coding-adventures-logic-gates
`,
		"logic-gates/logic-gates.cabal":         `name: logic-gates`,
		"bitset/coding-adventures-bitset.cabal": `name: coding-adventures-bitset`,
	})

	packages := []discovery.Package{
		{Name: "haskell/programs/build-tool", Path: filepath.Join(root, "build-tool"), Language: "haskell"},
		{Name: "haskell/logic-gates", Path: filepath.Join(root, "logic-gates"), Language: "haskell"},
		{Name: "haskell/bitset", Path: filepath.Join(root, "bitset"), Language: "haskell"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parseHaskellDeps(packages[0], known)

	if len(deps) != 2 ||
		deps[0] != "haskell/logic-gates" ||
		deps[1] != "haskell/bitset" {
		t.Fatalf("expected plain and prefixed Haskell dependencies without self-reference, got %v", deps)
	}
}

func TestFindCabalFileRejectsMultipleManifests(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg/first.cabal":  "name: first\n",
		"pkg/second.cabal": "name: second\n",
	})

	if got := findCabalFile(filepath.Join(root, "pkg")); got != "" {
		t.Fatalf("findCabalFile() = %q, want ambiguous manifests rejected", got)
	}
}

func TestDependencyScopeMapsSharedToolchainFamilies(t *testing.T) {
	tests := map[string]string{
		"python": "python",
		"wasm":   "wasm",
		"csharp": "dotnet",
		"fsharp": "dotnet",
		"dotnet": "dotnet",
	}

	for language, want := range tests {
		if got := dependencyScope(language); got != want {
			t.Fatalf("dependencyScope(%q) = %q, want %q", language, got, want)
		}
	}
}

// ---------------------------------------------------------------------------
// Tests for ResolveDependencies
// ---------------------------------------------------------------------------

func TestResolveDepsNoDeps(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg-a/pyproject.toml": `[project]
name = "coding-adventures-pkg-a"
dependencies = []
`,
		"pkg-b/pyproject.toml": `[project]
name = "coding-adventures-pkg-b"
dependencies = []
`,
	})

	packages := []discovery.Package{
		{Name: "python/pkg-a", Path: filepath.Join(root, "pkg-a"), Language: "python"},
		{Name: "python/pkg-b", Path: filepath.Join(root, "pkg-b"), Language: "python"},
	}

	graph := mustResolveDependencies(t, packages)

	// Both nodes should exist.
	if !graph.HasNode("python/pkg-a") || !graph.HasNode("python/pkg-b") {
		t.Fatal("expected both nodes in graph")
	}

	// No edges.
	edges := graph.Edges()
	if len(edges) != 0 {
		t.Fatalf("expected 0 edges, got %d", len(edges))
	}
}

func TestResolveDepsWithDeps(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg-a/pyproject.toml": `[project]
name = "coding-adventures-pkg-a"
dependencies = ["coding-adventures-pkg-b"]
`,
		"pkg-b/pyproject.toml": `[project]
name = "coding-adventures-pkg-b"
dependencies = []
`,
	})

	packages := []discovery.Package{
		{Name: "python/pkg-a", Path: filepath.Join(root, "pkg-a"), Language: "python"},
		{Name: "python/pkg-b", Path: filepath.Join(root, "pkg-b"), Language: "python"},
	}

	graph := mustResolveDependencies(t, packages)

	// Edge: pkg-b → pkg-a (pkg-a depends on pkg-b).
	if !graph.HasEdge("python/pkg-b", "python/pkg-a") {
		t.Fatal("expected edge python/pkg-b → python/pkg-a")
	}
}

func TestResolveDependenciesKeepsLanguageScopedNameMappings(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"elixir/document_ast_sanitizer/mix.exs": `defmodule X do
  def project, do: [app: :x, version: "0.1.0", deps: deps()]
  defp deps, do: [{:coding_adventures_document_ast, path: "../document_ast"}]
end
`,
		"elixir/document_ast/mix.exs": `defmodule X do
  def project, do: [app: :coding_adventures_document_ast, version: "0.1.0", deps: []]
end
`,
		"ruby/document_ast/document_ast.gemspec": `Gem::Specification.new do |spec|
  spec.name = "coding_adventures_document_ast"
end
`,
	})

	packages := []discovery.Package{
		{Name: "elixir/document_ast_sanitizer", Path: filepath.Join(root, "elixir/document_ast_sanitizer"), Language: "elixir"},
		{Name: "elixir/document_ast", Path: filepath.Join(root, "elixir/document_ast"), Language: "elixir"},
		{Name: "ruby/document_ast", Path: filepath.Join(root, "ruby/document_ast"), Language: "ruby"},
	}

	graph := mustResolveDependencies(t, packages)

	if !graph.HasEdge("elixir/document_ast", "elixir/document_ast_sanitizer") {
		t.Fatal("expected Elixir dependency to resolve to the Elixir package")
	}
	if graph.HasEdge("ruby/document_ast", "elixir/document_ast_sanitizer") {
		t.Fatal("did not expect Elixir dependency to resolve to the Ruby package")
	}
}

func TestResolveElixirDepsSupportsPlainAppAtoms(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"elixir/sql_csv_source/mix.exs": `defmodule X do
  def project, do: [app: :coding_adventures_sql_csv_source, version: "0.1.0", deps: deps()]
  defp deps, do: [{:csv_parser, path: "../csv_parser"}]
end
`,
		"elixir/csv_parser/mix.exs": `defmodule X do
  def project, do: [app: :csv_parser, version: "0.1.0", deps: []]
end
`,
	})

	packages := []discovery.Package{
		{Name: "elixir/sql_csv_source", Path: filepath.Join(root, "elixir/sql_csv_source"), Language: "elixir"},
		{Name: "elixir/csv_parser", Path: filepath.Join(root, "elixir/csv_parser"), Language: "elixir"},
	}

	graph := mustResolveDependencies(t, packages)

	if !graph.HasEdge("elixir/csv_parser", "elixir/sql_csv_source") {
		t.Fatal("expected Elixir dependency with plain app atom to resolve")
	}
}

func TestResolveDiamondDeps(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg-a/pyproject.toml": `[project]
name = "coding-adventures-pkg-a"
dependencies = ["coding-adventures-pkg-b", "coding-adventures-pkg-c"]
`,
		"pkg-b/pyproject.toml": `[project]
name = "coding-adventures-pkg-b"
dependencies = ["coding-adventures-pkg-d"]
`,
		"pkg-c/pyproject.toml": `[project]
name = "coding-adventures-pkg-c"
dependencies = ["coding-adventures-pkg-d"]
`,
		"pkg-d/pyproject.toml": `[project]
name = "coding-adventures-pkg-d"
dependencies = []
`,
	})

	packages := []discovery.Package{
		{Name: "python/pkg-a", Path: filepath.Join(root, "pkg-a"), Language: "python"},
		{Name: "python/pkg-b", Path: filepath.Join(root, "pkg-b"), Language: "python"},
		{Name: "python/pkg-c", Path: filepath.Join(root, "pkg-c"), Language: "python"},
		{Name: "python/pkg-d", Path: filepath.Join(root, "pkg-d"), Language: "python"},
	}

	graph := mustResolveDependencies(t, packages)

	// Verify edge count: d→b, d→c, b→a, c→a = 4 edges.
	edges := graph.Edges()
	if len(edges) != 4 {
		t.Fatalf("expected 4 edges in diamond, got %d: %v", len(edges), edges)
	}

	// Verify independent groups.
	groups, err := graph.IndependentGroups()
	if err != nil {
		t.Fatal(err)
	}
	if len(groups) != 3 {
		t.Fatalf("expected 3 levels, got %d", len(groups))
	}
}

func TestBuildKnownNamesPython(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/logic-gates", Path: "/repo/packages/python/logic-gates", Language: "python"},
	}
	known := BuildKnownNames(packages)
	if known["coding-adventures-logic-gates"] != "python/logic-gates" {
		t.Fatalf("expected python/logic-gates, got %s", known["coding-adventures-logic-gates"])
	}
}

func TestBuildKnownNamesRuby(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"compiler-ir/coding_adventures_compiler_ir.gemspec": `Gem::Specification.new do |spec|
  spec.name = "coding_adventures_compiler_ir"
end
`,
	})
	packages := []discovery.Package{
		{Name: "ruby/compiler-ir", Path: filepath.Join(root, "compiler-ir"), Language: "ruby"},
	}
	known := BuildKnownNames(packages)
	if known["coding_adventures_compiler-ir"] != "ruby/compiler-ir" {
		t.Fatalf("expected derived ruby/compiler-ir alias, got %s", known["coding_adventures_compiler-ir"])
	}
	if known["coding_adventures_compiler_ir"] != "ruby/compiler-ir" {
		t.Fatalf("expected declared ruby/compiler-ir alias, got %s", known["coding_adventures_compiler_ir"])
	}
}

func TestBuildKnownNamesTypescript(t *testing.T) {
	packages := []discovery.Package{
		{Name: "typescript/logic-gates", Path: "/repo/packages/typescript/logic-gates", Language: "typescript"},
	}
	known := BuildKnownNames(packages)
	if known["@coding-adventures/logic-gates"] != "typescript/logic-gates" {
		t.Fatalf("expected typescript/logic-gates, got %s", known["@coding-adventures/logic-gates"])
	}
	if known["logic-gates"] != "typescript/logic-gates" {
		t.Fatalf("expected unscoped mapping for typescript/logic-gates, got %s", known["logic-gates"])
	}
}

func TestParseTypescriptDeps(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg-a/package.json": `{
  "name": "@coding-adventures/pkg-a",
  "dependencies": {
    "@coding-adventures/pkg-b": "file:../pkg-b",
    "@coding-adventures/pkg-c": "file:../pkg-c"
  }
}`,
		"pkg-b/package.json": `{
  "name": "@coding-adventures/pkg-b"
}`,
		"pkg-c/package.json": `{
  "name": "@coding-adventures/pkg-c"
}`,
	})

	packages := []discovery.Package{
		{Name: "typescript/pkg-a", Path: filepath.Join(root, "pkg-a"), Language: "typescript"},
		{Name: "typescript/pkg-b", Path: filepath.Join(root, "pkg-b"), Language: "typescript"},
		{Name: "typescript/pkg-c", Path: filepath.Join(root, "pkg-c"), Language: "typescript"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parseTypescriptDeps(packages[0], known)

	if len(deps) != 2 {
		t.Fatalf("expected 2 deps, got %d: %v", len(deps), deps)
	}
}

func TestParseTypescriptDepsIncludesDevDependenciesAndUnscopedNames(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg-a/package.json": `{
  "name": "pkg-a",
  "dependencies": {
    "@coding-adventures/pkg-b": "file:../pkg-b"
  },
  "devDependencies": {
    "pkg-c": "file:../pkg-c"
  }
}`,
		"pkg-b/package.json": `{
  "name": "@coding-adventures/pkg-b"
}`,
		"pkg-c/package.json": `{
  "name": "pkg-c"
}`,
	})

	packages := []discovery.Package{
		{Name: "typescript/pkg-a", Path: filepath.Join(root, "pkg-a"), Language: "typescript"},
		{Name: "typescript/pkg-b", Path: filepath.Join(root, "pkg-b"), Language: "typescript"},
		{Name: "typescript/pkg-c", Path: filepath.Join(root, "pkg-c"), Language: "typescript"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parseTypescriptDeps(packages[0], known)

	if len(deps) != 2 {
		t.Fatalf("expected 2 deps, got %d: %v", len(deps), deps)
	}
}

func TestParseTypescriptDepsNoPackageJSON(t *testing.T) {
	root := t.TempDir()
	pkg := discovery.Package{Name: "typescript/pkg-x", Path: root, Language: "typescript"}
	deps := diskManifests().parseTypescriptDeps(pkg, map[string]string{})
	if len(deps) != 0 {
		t.Fatalf("expected 0 deps, got %d", len(deps))
	}
}

func TestParseTypescriptDepsExternalSkipped(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg-a/package.json": `{
  "name": "@coding-adventures/pkg-a",
  "dependencies": {
    "vitest": "^1.0.0",
    "typescript": "^5.0.0"
  }
}`,
	})

	pkg := discovery.Package{Name: "typescript/pkg-a", Path: filepath.Join(root, "pkg-a"), Language: "typescript"}
	deps := diskManifests().parseTypescriptDeps(pkg, map[string]string{})
	if len(deps) != 0 {
		t.Fatalf("expected external deps to be skipped, got %d", len(deps))
	}
}

func TestTypescriptResolutionConformanceFixture(t *testing.T) {
	fixture := loadResolutionFixture(t, "resolution-typescript-field-aware.json")
	_, packages := materializeResolutionFixture(t, fixture)
	graph := mustResolveDependencies(t, packages)

	edges := graph.Edges()
	if len(edges) != len(fixture.Expected.Result.Edges) {
		t.Fatalf("dependency edge count = %d, want %d: %v", len(edges), len(fixture.Expected.Result.Edges), edges)
	}
	for _, edge := range fixture.Expected.Result.Edges {
		if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
			t.Fatalf("missing expected dependency edge %v in %v", edge, edges)
		}
	}
}

func TestBuildKnownNamesDart(t *testing.T) {
	packages := []discovery.Package{
		{Name: "dart/logic-gates", Path: "/repo/packages/dart/logic-gates", Language: "dart"},
	}
	known := BuildKnownNames(packages)
	if known["coding_adventures_logic_gates"] != "dart/logic-gates" {
		t.Fatalf("expected dart/logic-gates, got %s", known["coding_adventures_logic_gates"])
	}
	if known["logic_gates"] != "dart/logic-gates" {
		t.Fatalf("expected unprefixed mapping for dart/logic-gates, got %s", known["logic_gates"])
	}
}

func TestParseDartDeps(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg-a/pubspec.yaml": `name: pkg_a
dependencies:
  coding_adventures_pkg_b: ^0.1.0
dev_dependencies:
  pkg_c:
    path: ../pkg-c
`,
		"pkg-b/pubspec.yaml": `name: coding_adventures_pkg_b
`,
		"pkg-c/pubspec.yaml": `name: pkg_c
`,
	})

	packages := []discovery.Package{
		{Name: "dart/pkg-a", Path: filepath.Join(root, "pkg-a"), Language: "dart"},
		{Name: "dart/pkg-b", Path: filepath.Join(root, "pkg-b"), Language: "dart"},
		{Name: "dart/pkg-c", Path: filepath.Join(root, "pkg-c"), Language: "dart"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parseDartDeps(packages[0], known)

	if len(deps) != 2 {
		t.Fatalf("expected 2 deps, got %d: %v", len(deps), deps)
	}
}

func TestParseDartDepsExternalSkipped(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"pkg-a/pubspec.yaml": `name: pkg_a
dependencies:
  collection: ^1.18.0
  args: ^2.6.0
`,
	})

	pkg := discovery.Package{Name: "dart/pkg-a", Path: filepath.Join(root, "pkg-a"), Language: "dart"}
	deps := diskManifests().parseDartDeps(pkg, map[string]string{})
	if len(deps) != 0 {
		t.Fatalf("expected external deps to be skipped, got %d", len(deps))
	}
}

func TestBuildKnownNamesRust(t *testing.T) {
	packages := []discovery.Package{
		{Name: "rust/logic-gates", Path: "/repo/packages/rust/logic-gates", Language: "rust"},
	}
	known := BuildKnownNames(packages)
	if known["logic-gates"] != "rust/logic-gates" {
		t.Fatalf("expected rust/logic-gates, got %s", known["logic-gates"])
	}
}

func TestParseRustDeps(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"arithmetic/Cargo.toml": `[package]
name = "arithmetic"
version = "0.1.0"
edition = "2021"
description = "Mentions gamma without depending on it"

[features]
gamma = ["gamma"]

[dependencies]
logic_alias = { package = "logic-gates", path = "../logic-gates" }
gamma = { version = "0.1.0", features = ["path"] }
serde = "1"

[dev-dependencies]
gamma = { path = "../gamma" }
`,
		"logic-gates/Cargo.toml": `[package]
name = "logic-gates"
version = "0.1.0"
edition = "2021"
`,
		"gamma/Cargo.toml": `[package]
name = "gamma"
version = "0.1.0"
edition = "2021"
`,
	})

	packages := []discovery.Package{
		{Name: "rust/arithmetic", Path: filepath.Join(root, "arithmetic"), Language: "rust"},
		{Name: "rust/logic-gates", Path: filepath.Join(root, "logic-gates"), Language: "rust"},
		{Name: "rust/gamma", Path: filepath.Join(root, "gamma"), Language: "rust"},
	}

	known := BuildKnownNames(packages)
	deps, err := diskManifests().parseRustDeps(packages[0], known)
	if err != nil {
		t.Fatal(err)
	}

	if len(deps) != 1 {
		t.Fatalf("expected 1 dep, got %d: %v", len(deps), deps)
	}
	if deps[0] != "rust/logic-gates" {
		t.Fatalf("expected rust/logic-gates, got %s", deps[0])
	}
}

func TestParseRustDepsNoCargoToml(t *testing.T) {
	root := t.TempDir()
	pkg := discovery.Package{Name: "rust/pkg-x", Path: root, Language: "rust"}
	deps, err := diskManifests().parseRustDeps(pkg, map[string]string{})
	if err != nil || len(deps) != 0 {
		t.Fatalf("expected 0 deps and no error, got %d, %v", len(deps), err)
	}
}

// TestRustResolutionConformanceFixture runs the Go reference reader against
// the shared case every build-tool front implements: inline and sub-table
// entries in [dependencies], [build-dependencies] and their target forms are
// edges; dev-dependencies (every form), [patch], registry entries, features
// and comments are not.
func TestRustResolutionConformanceFixture(t *testing.T) {
	fixture := loadResolutionFixture(t, "resolution-rust-field-aware.json")
	_, packages := materializeResolutionFixture(t, fixture)
	graph := mustResolveDependencies(t, packages)

	edges := graph.Edges()
	if len(edges) != len(fixture.Expected.Result.Edges) {
		t.Fatalf("dependency edge count = %d, want %d: %v", len(edges), len(fixture.Expected.Result.Edges), edges)
	}
	for _, edge := range fixture.Expected.Result.Edges {
		if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
			t.Fatalf("missing expected dependency edge %v in %v", edge, edges)
		}
	}
}

// TestCargoLinkDependencyNames pins each line rule of the Cargo contract in
// code/specs/build-tool-conformance.md, one manifest shape per case.
func TestCargoLinkDependencyNames(t *testing.T) {
	cases := []struct {
		name     string
		manifest string
		want     []string
	}{
		{"top-level inline", "[dependencies]\na = { path = \"../a\" }\n", []string{"a"}},
		{"build-dependencies", "[build-dependencies]\na = { path = \"../a\" }\n", []string{"a"}},
		{"legacy build_dependencies", "[build_dependencies]\na = { path = \"../a\" }\n", []string{"a"}},
		{"quoted cfg target", "[target.'cfg(any(target_os = \"linux\", windows))'.dependencies]\na = { path = \"../a\" }\n", []string{"a"}},
		{"bare triple target build", "[target.x86_64-pc-windows-msvc.build-dependencies]\na = { path = \"../a\" }\n", []string{"a"}},
		{"legacy target build", "[target.'cfg(unix)'.build_dependencies]\na = { path = \"../a\" }\n", []string{"a"}},
		{"spaced header segments", "[ target . 'cfg(unix)' . dependencies ]\na = { path = \"../a\" }\n", []string{"a"}},
		{"quoted table segment", "[\"dependencies\"]\na = { path = \"../a\" }\n", []string{"a"}},
		{"sub-table", "[dependencies.a]\nversion = \"1\"\npath = \"../a\"\n", []string{"a"}},
		{"sub-table rename before path", "[build-dependencies.x]\npackage = \"A\"\npath = '../a'\n", []string{"a"}},
		{"target sub-table, dotted quoted triple", "[target.\"thumbv8m.main-none-eabihf\".dependencies.a]\npath = \"../a\"\n", []string{"a"}},
		{"quoted sub-table key", "[dependencies.\"a\"]\npath = \"../a\"\n", []string{"a"}},
		{"sub-table without path", "[dependencies.a]\nversion = \"1\"\n", nil},
		{"sub-table first path wins, ended by header", "[dependencies.a]\npath = \"../a\"\npath = \"../b\"\n[package]\nname = \"z\"\n", []string{"a"}},
		{"sub-table non-string path", "[dependencies.a]\npath = 1\n", nil},
		{"sub-table empty path", "[dependencies.a]\npath = \"\"\n", nil},
		{"sub-table capitalised Path key", "[dependencies.a]\nPath = \"../a\"\n", nil},
		{"rename", "[dependencies]\nx = { package = \"Logic-Gates\", path = \"../g\" }\n", []string{"logic-gates"}},
		{"capitalised Package is not a rename", "[dependencies]\nx = { Package = \"y\", path = \"../g\" }\n", []string{"x"}},
		{"capitalised Path is not a path", "[dependencies]\nx = { Path = \"../g\" }\n", nil},
		{"version plus path with trailing comment", "[dependencies]\na = { version = \"1\", path = \"../a\" } # b = { path = \"../b\" }\n", []string{"a"}},
		{"hash inside a string is not a comment", "[dependencies]\na = { path = \"../a#1\" }\n", []string{"a"}},
		{"quoted entry key", "[dependencies]\n\"a\" = { path = \"../a\" }\n", []string{"a"}},
		{"registry entry with path feature", "[dependencies]\na = { version = \"1\", features = [\"path\", \"x\"] }\nb = \"1\"\n", nil},
		{"nested table path is not the entry's", "[dependencies]\na = { x = { path = \"../a\" } }\n", nil},
		{"features array commas do not split fields", "[dependencies]\na = { features = [\"p\", \"q\"], path = \"../a\" }\n", []string{"a"}},
		{"empty path", "[dependencies]\na = { path = \"\" }\n", nil},
		{"array continued onto later lines", "[dependencies]\na = { path = \"../a\", features = [\n    \"x\", # [not-a-header]\n] }\nb = { path = \"../b\" }\n", []string{"a", "b"}},
		{"continuation lines are not headers", "[dependencies]\na = { path = \"../a\", features = [\n[\"x\"]\n] }\nb = { path = \"../b\" }\n", []string{"a", "b"}},
		{"braces continued onto later lines", "[dependencies]\na = { version = \"1\",\n  path = \"../a\" }\n", []string{"a"}},
		{"file ends inside the value", "[dependencies]\na = { path = \"../a\", features = [\n  \"x\",\n", nil},
		{"continued value must end with a brace", "[dependencies]\na = { path = \"../a\", features = [\n] } x\n", nil},
		{"dotted key is out of scope", "[dependencies]\na.path = \"../a\"\n", nil},
		{"commented-out entry", "[dependencies]\n# a = { path = \"../a\" }\n", nil},
		{"dev-dependencies", "[dev-dependencies]\na = { path = \"../a\" }\n[dev_dependencies]\nb = { path = \"../b\" }\n", nil},
		{"target dev-dependencies", "[target.'cfg(unix)'.dev-dependencies]\na = { path = \"../a\" }\n", nil},
		{"dev-dependencies sub-table", "[dev-dependencies.a]\npath = \"../a\"\n", nil},
		{"patch, replace, workspace", "[patch.crates-io]\na = { path = \"../a\" }\n[workspace.dependencies]\nb = { path = \"../b\" }\n[replace]\n\"c:1.0.0\" = { path = \"../c\" }\n", nil},
		{"capitalised table name", "[Dependencies]\na = { path = \"../a\" }\n", nil},
		{"features sub-table of a dependency", "[dependencies.a.features]\npath = \"../a\"\n", nil},
		{"target table itself", "[target.'cfg(unix)']\na = { path = \"../a\" }\n", nil},
		{"array of tables ends the table", "[dependencies]\n[[bin]]\na = { path = \"../a\" }\n", nil},
		{"malformed header ends the table", "[dependencies]\n[a b]\nc = { path = \"../c\" }\n", nil},
		{"unterminated quoted header ends the table", "[dependencies]\n[target.'cfg(unix).dependencies]\nc = { path = \"../c\" }\n", nil},
		{"CRLF and BOM", "\ufeff[dependencies]\r\na = { path = \"../a\" }\r\n", []string{"a"}},
		{"union across tables keeps duplicates for the caller", "[dependencies]\na = { path = \"../a\" }\n[build-dependencies]\na = { path = \"../a\" }\n", []string{"a", "a"}},
		{"quoted inline path key", "[dependencies]\na = { \"path\" = \"../a\" }\n", []string{"a"}},
		{"literal-quoted inline path key", "[dependencies]\na = { 'path' = \"../a\" }\n", []string{"a"}},
		{"quoted inline package key renames", "[dependencies]\nx = { \"package\" = \"a\", path = \"../a\" }\n", []string{"a"}},
		{"quoted capitalised inline Path key", "[dependencies]\na = { \"Path\" = \"../a\" }\n", nil},
		{"escaped inline path key is compared verbatim", "[dependencies]\na = { \"pa\\u0074h\" = \"../a\" }\n", nil},
		{"dotted inline field key", "[dependencies]\na = { path.x = \"../a\" }\n", nil},
		{"quoted sub-table path key", "[dependencies.a]\n\"path\" = \"../a\"\n", []string{"a"}},
		{"quoted sub-table package key", "[dependencies.x]\n'package' = \"a\"\npath = \"../a\"\n", []string{"a"}},
		{"quoted capitalised sub-table Path key", "[dependencies.a]\n\"Path\" = \"../a\"\n", nil},
		{"open string continues across the join", "[dependencies]\na = { path = \"../a\", x = \"q [\n\" }\n", []string{"a"}},
		{"line-final backslash escapes the joining space", "[dependencies]\na = { x = \"q\\\n\", path = \"../a\" }\n", []string{"a"}},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			got, err := cargoLinkDependencyNames(tc.manifest)
			if err != nil || !reflect.DeepEqual(got, tc.want) {
				t.Fatalf("cargoLinkDependencyNames(%q) = %#v, %v, want %#v", tc.manifest, got, err, tc.want)
			}
		})
	}
}

// TestCargoLinkDependencyNamesIsLinear proves the continuation join is
// linear in the entry's length. Rescanning the whole joined value for every
// appended line is quadratic: before the fix a 20 000-line continuation
// (about 400 KB) took tens of seconds; linear work takes milliseconds. The
// entry is far past the size caps, so the reader must ALSO refuse it — but
// only after reading at most maxCargoEntryLines lines, so the uncapped
// scanner is exercised directly too.
func TestCargoLinkDependencyNamesIsLinear(t *testing.T) {
	const continuationLines = 20000
	var manifest strings.Builder
	manifest.WriteString("[dependencies]\na = { path = \"../a\", features = [\n")
	for line := 0; line < continuationLines; line++ {
		manifest.WriteString("  \"feature-name-padding\",\n")
	}
	manifest.WriteString("] }\n")

	// The scanner itself: feed every piece of the joined value once.
	start := time.Now()
	var scanner tomlBracketScanner
	for _, line := range strings.Split(manifest.String(), "\n") {
		scanner.feed(" ")
		scanner.feed(line)
	}
	if scanner.depth != 0 {
		t.Fatalf("depth after the whole entry = %d, want 0", scanner.depth)
	}
	// The reader: refused at the line cap, quickly.
	names, err := cargoLinkDependencyNames(manifest.String())
	if elapsed := time.Since(start); elapsed > 2*time.Second {
		t.Fatalf("a %d-line continuation took %v; the join must be linear", continuationLines, elapsed)
	}
	if err == nil || !strings.Contains(err.Error(), "line 2: one dependency entry spans more than 256 lines") {
		t.Fatalf("cargoLinkDependencyNames = %v, %v; want the entry-size refusal", names, err)
	}
}

// TestCargoLinkDependencyNamesEntryCaps pins the two refusals at their
// edges: a continuation of exactly maxCargoEntryLines non-blank lines is
// read (blank lines do not count), one more is refused, and so is an entry
// past maxCargoEntryBytes on few lines.
func TestCargoLinkDependencyNamesEntryCaps(t *testing.T) {
	entry := func(featureLines int, feature string) string {
		var text strings.Builder
		text.WriteString("[dependencies]\na = { path = \"../a\", features = [\n")
		for line := 0; line < featureLines; line++ {
			text.WriteString("\"" + feature + "\",\n\n")
		}
		text.WriteString("] }\n")
		return text.String()
	}
	// first line + features + the closing line = maxCargoEntryLines.
	if names, err := cargoLinkDependencyNames(entry(maxCargoEntryLines-2, "x")); err != nil || !reflect.DeepEqual(names, []string{"a"}) {
		t.Fatalf("an entry of exactly %d lines = %v, %v; want [a]", maxCargoEntryLines, names, err)
	}
	if _, err := cargoLinkDependencyNames(entry(maxCargoEntryLines-1, "x")); err == nil {
		t.Fatalf("an entry of %d lines was read; want a refusal", maxCargoEntryLines+1)
	}
	if _, err := cargoLinkDependencyNames(entry(4, strings.Repeat("x", maxCargoEntryBytes/4))); err == nil {
		t.Fatalf("an entry past %d bytes was read; want a refusal", maxCargoEntryBytes)
	}
}

// TestParseRustDepsRefusesOversizedManifests checks that the edge reader
// carries the strict reader's own guards, since it runs first: a manifest
// that is not a regular file, one past maxCargoManifestBytes, and one entry
// past the entry caps are *CargoManifestError, and resolution fails with it.
func TestParseRustDepsRefusesOversizedManifests(t *testing.T) {
	longEntry := "[dependencies]\na = { path = \"../a\", features = [\n" +
		strings.Repeat("\"x\",\n", maxCargoEntryLines+1) + "] }\n"
	for name, manifest := range map[string]string{
		"too large":  "[package]\nname = \"app\"\n" + strings.Repeat("# padding\n", maxCargoManifestBytes/10+1),
		"long entry": "[package]\nname = \"app\"\n" + longEntry,
	} {
		t.Run(name, func(t *testing.T) {
			root := makeFixture(t, map[string]string{"app/Cargo.toml": manifest, "a/Cargo.toml": "[package]\nname = \"a\"\n"})
			packages := []discovery.Package{
				{Name: "rust/app", Path: filepath.Join(root, "app"), Language: "rust"},
				{Name: "rust/a", Path: filepath.Join(root, "a"), Language: "rust"},
			}
			var manifestError *CargoManifestError
			if _, err := diskManifests().parseRustDeps(packages[0], BuildKnownNames(packages)); !errors.As(err, &manifestError) {
				t.Fatalf("parseRustDeps error = %v, want a *CargoManifestError", err)
			}
			if _, err := ResolveDependencies(packages); !errors.As(err, &manifestError) {
				t.Fatalf("ResolveDependencies error = %v, want a *CargoManifestError", err)
			}
		})
	}
	t.Run("not a regular file", func(t *testing.T) {
		root := makeFixture(t, map[string]string{"real/Cargo.toml": "[package]\nname = \"app\"\n", "app/BUILD": "x\n"})
		if err := os.Symlink(filepath.Join(root, "real", "Cargo.toml"), filepath.Join(root, "app", "Cargo.toml")); err != nil {
			t.Skipf("symlinks unavailable: %v", err)
		}
		pkg := discovery.Package{Name: "rust/app", Path: filepath.Join(root, "app"), Language: "rust"}
		var manifestError *CargoManifestError
		if _, err := diskManifests().parseRustDeps(pkg, map[string]string{}); !errors.As(err, &manifestError) ||
			!strings.Contains(err.Error(), "is not a regular file") {
			t.Fatalf("parseRustDeps error = %v, want the regular-file refusal", err)
		}
	})
}

// TestRustSelfEdgeIsADiagnostic checks that a Cargo path entry resolving to
// the package itself — by its directory alias or by its [package] name — is
// the contract's DEPENDENCY_SELF_EDGE with a repository-relative manifest,
// not a directed-graph panic.
func TestRustSelfEdgeIsADiagnostic(t *testing.T) {
	for name, entry := range map[string]string{
		"directory alias": "[dependencies]\napp-dir = { path = \".\" }\n",
		"cargo name":      "[build-dependencies.self]\npackage = \"app-crate\"\npath = \".\"\n",
		"target table":    "[target.'cfg(unix)'.dependencies]\napp-crate = { path = \".\" }\n",
	} {
		t.Run(name, func(t *testing.T) {
			root := makeFixture(t, map[string]string{
				"code/packages/rust/app-dir/Cargo.toml": "[package]\nname = \"app-crate\"\n\n" + entry,
			})
			packages := []discovery.Package{{
				Name: "rust/app-dir", Path: filepath.Join(root, "code", "packages", "rust", "app-dir"), Language: "rust",
			}}
			var selfEdge *DependencySelfEdgeError
			_, err := ResolveDependencies(packages)
			if !errors.As(err, &selfEdge) {
				t.Fatalf("ResolveDependencies error = %v, want a *DependencySelfEdgeError", err)
			}
			want := DependencySelfEdgeError{
				Code: "DEPENDENCY_SELF_EDGE", Package: "rust/app-dir",
				Manifest: "code/packages/rust/app-dir/Cargo.toml", Dependency: "rust/app-dir",
			}
			if *selfEdge != want {
				t.Fatalf("self-edge diagnostic = %+v, want %+v", *selfEdge, want)
			}
			if got := err.Error(); got != "DEPENDENCY_SELF_EDGE: package=rust/app-dir manifest=code/packages/rust/app-dir/Cargo.toml dependency=rust/app-dir" {
				t.Fatalf("self-edge message = %q", got)
			}
		})
	}
}

// TestParseRustDepsCollapsesDuplicateLinks checks that a crate named by two
// link tables yields one dependency, and that unknown names are dropped.
func TestParseRustDepsCollapsesDuplicateLinks(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"app/Cargo.toml": "[package]\nname = \"app\"\n\n[dependencies]\nlib = { path = \"../lib\" }\n" +
			"serde = { path = \"../vendored-serde\" }\n\n[build-dependencies]\nlib = { path = \"../lib\" }\n\n" +
			"[target.'cfg(windows)'.dependencies.lib]\npath = \"../lib\"\n",
		"lib/Cargo.toml": "[package]\nname = \"lib\"\n",
	})
	packages := []discovery.Package{
		{Name: "rust/app", Path: filepath.Join(root, "app"), Language: "rust"},
		{Name: "rust/lib", Path: filepath.Join(root, "lib"), Language: "rust"},
	}
	if got, err := diskManifests().parseRustDeps(packages[0], BuildKnownNames(packages)); err != nil || !reflect.DeepEqual(got, []string{"rust/lib"}) {
		t.Fatalf("parseRustDeps = %v, %v, want [rust/lib]", got, err)
	}
}

// ---------------------------------------------------------------------------
// Tests for Perl dependency parsing
// ---------------------------------------------------------------------------

func TestParsePerlDepsSingleDep(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"bitset/cpanfile": `requires 'coding-adventures-logic-gates';

on 'test' => sub {
    requires 'Test2::V0';
};
`,
		"logic-gates/cpanfile": `on 'test' => sub {
    requires 'Test2::V0';
};
`,
	})

	packages := []discovery.Package{
		{Name: "perl/bitset", Path: filepath.Join(root, "bitset"), Language: "perl"},
		{Name: "perl/logic-gates", Path: filepath.Join(root, "logic-gates"), Language: "perl"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parsePerlDeps(packages[0], known)

	if len(deps) != 1 {
		t.Fatalf("expected 1 dep, got %d: %v", len(deps), deps)
	}
	if deps[0] != "perl/logic-gates" {
		t.Errorf("expected perl/logic-gates, got %s", deps[0])
	}
}

func TestParsePerlDepsMultipleDeps(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"arithmetic/cpanfile": `requires 'coding-adventures-logic-gates';
requires 'coding-adventures-bitset', '>= 0.01';

on 'test' => sub {
    requires 'Test2::V0';
};
`,
		"logic-gates/cpanfile": "",
		"bitset/cpanfile":      "",
	})

	packages := []discovery.Package{
		{Name: "perl/arithmetic", Path: filepath.Join(root, "arithmetic"), Language: "perl"},
		{Name: "perl/logic-gates", Path: filepath.Join(root, "logic-gates"), Language: "perl"},
		{Name: "perl/bitset", Path: filepath.Join(root, "bitset"), Language: "perl"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parsePerlDeps(packages[0], known)

	if len(deps) != 2 {
		t.Fatalf("expected 2 deps, got %d: %v", len(deps), deps)
	}
}

func TestParsePerlDepsExternalSkipped(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"my-pkg/cpanfile": `requires 'Moo';
requires 'JSON::PP';

on 'test' => sub {
    requires 'Test2::V0';
};
`,
	})

	packages := []discovery.Package{
		{Name: "perl/my-pkg", Path: filepath.Join(root, "my-pkg"), Language: "perl"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parsePerlDeps(packages[0], known)

	if len(deps) != 0 {
		t.Fatalf("expected 0 deps (all external), got %d: %v", len(deps), deps)
	}
}

func TestParsePerlDepsCommentSkipped(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"my-pkg/cpanfile": `# requires 'coding-adventures-logic-gates';
requires 'coding-adventures-bitset';
`,
		"logic-gates/cpanfile": "",
		"bitset/cpanfile":      "",
	})

	packages := []discovery.Package{
		{Name: "perl/my-pkg", Path: filepath.Join(root, "my-pkg"), Language: "perl"},
		{Name: "perl/logic-gates", Path: filepath.Join(root, "logic-gates"), Language: "perl"},
		{Name: "perl/bitset", Path: filepath.Join(root, "bitset"), Language: "perl"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parsePerlDeps(packages[0], known)

	if len(deps) != 1 {
		t.Fatalf("expected 1 dep (comment skipped), got %d: %v", len(deps), deps)
	}
	if deps[0] != "perl/bitset" {
		t.Errorf("expected perl/bitset, got %s", deps[0])
	}
}

func TestParsePerlDepsMissingCpanfile(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"my-pkg/lib/Foo.pm": "package Foo; 1;",
	})

	packages := []discovery.Package{
		{Name: "perl/my-pkg", Path: filepath.Join(root, "my-pkg"), Language: "perl"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parsePerlDeps(packages[0], known)

	if len(deps) != 0 {
		t.Fatalf("expected 0 deps (no cpanfile), got %d: %v", len(deps), deps)
	}
}

func TestParsePerlDepsDoubleQuotes(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"my-pkg/cpanfile":      `requires "coding-adventures-logic-gates";`,
		"logic-gates/cpanfile": "",
	})

	packages := []discovery.Package{
		{Name: "perl/my-pkg", Path: filepath.Join(root, "my-pkg"), Language: "perl"},
		{Name: "perl/logic-gates", Path: filepath.Join(root, "logic-gates"), Language: "perl"},
	}

	known := BuildKnownNames(packages)
	deps := diskManifests().parsePerlDeps(packages[0], known)

	if len(deps) != 1 {
		t.Fatalf("expected 1 dep (double quotes), got %d: %v", len(deps), deps)
	}
}

func TestPerlResolutionConformanceFixture(t *testing.T) {
	fixture := loadResolutionFixture(t, "resolution-perl-field-aware.json")
	_, packages := materializeResolutionFixture(t, fixture)
	graph := mustResolveDependencies(t, packages)

	edges := graph.Edges()
	if len(edges) != len(fixture.Expected.Result.Edges) {
		t.Fatalf("dependency edge count = %d, want %d: %v", len(edges), len(fixture.Expected.Result.Edges), edges)
	}
	for _, edge := range fixture.Expected.Result.Edges {
		if len(edge) != 2 || !graph.HasEdge(edge[0], edge[1]) {
			t.Fatalf("missing expected dependency edge %v in %v", edge, edges)
		}
	}
}

func TestBuildKnownNamesPerl(t *testing.T) {
	packages := []discovery.Package{
		{Name: "perl/logic-gates", Path: "/repo/code/packages/perl/logic-gates", Language: "perl"},
		{Name: "perl/bitset", Path: "/repo/code/packages/perl/bitset", Language: "perl"},
	}
	known := BuildKnownNames(packages)

	if known["coding-adventures-logic-gates"] != "perl/logic-gates" {
		t.Errorf("expected perl/logic-gates, got %s", known["coding-adventures-logic-gates"])
	}
	if known["coding-adventures-bitset"] != "perl/bitset" {
		t.Errorf("expected perl/bitset, got %s", known["coding-adventures-bitset"])
	}
}

func TestBuildKnownNamesGo(t *testing.T) {
	root := makeFixture(t, map[string]string{
		"directed-graph/go.mod": `module github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph

go 1.26
`,
	})
	packages := []discovery.Package{
		{Name: "go/directed-graph", Path: filepath.Join(root, "directed-graph"), Language: "go"},
	}
	known := BuildKnownNames(packages)
	expected := "go/directed-graph"
	if known["github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"] != expected {
		t.Fatalf("expected %s, got %s", expected, known["github.com/adhithyan15/coding-adventures/code/packages/go/directed-graph"])
	}
}
