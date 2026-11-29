package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestHistoricalWebVectorsSelectionHashAndKilnInputsAreExact(t *testing.T) {
	packages := []discovery.Package{
		{Name: "python/historical-web", Language: "python"},
		{Name: "go/historical-web", Language: "go"},
		{Name: "rust/historical-web", Language: "rust"},
		{Name: "rust/historical-web-twig", Language: "rust"},
		{Name: "typescript/historical-web", Language: "typescript"},
		{Name: "rust/test-bootstrap", Language: "rust"},
		{Name: "typescript/test-bootstrap", Language: "typescript"},
		{Name: "ruby/historical_web", Language: "ruby"},
		{Name: "ruby/test_bootstrap", Language: "ruby"},
		{Name: "c/historical-web", Language: "c"},
		{Name: "c/iso-harness", Language: "c"},
		{Name: "c/test-bootstrap", Language: "c"},
		{Name: "c/bounded-json", Language: "c"},
		{Name: "cpp/historical-web", Language: "cpp"},
		{Name: "cpp/bounded-json", Language: "cpp"},
		{Name: "cpp/test-bootstrap", Language: "cpp"},
		{Name: "csharp/historical-web", Language: "csharp"},
		{Name: "csharp/test-bootstrap", Language: "csharp"},
		{Name: "fsharp/historical-web", Language: "fsharp"},
		{Name: "fsharp/test-bootstrap", Language: "fsharp"},
		{Name: "java/historical-web", Language: "java"},
		{Name: "java/test-bootstrap", Language: "java"},
		{Name: "kotlin/historical-web", Language: "kotlin"},
		{Name: "kotlin/test-bootstrap", Language: "kotlin"},
		{Name: "perl/historical-web", Language: "perl"},
		{Name: "perl/test-bootstrap", Language: "perl"},
		{Name: "lua/historical_web", Language: "lua"},
		{Name: "lua/test_bootstrap", Language: "lua"},
		{Name: "elixir/historical_web", Language: "elixir"},
		{Name: "haskell/historical-web", Language: "haskell"},
		{Name: "ocaml/historical-web", Language: "ocaml"},
		{Name: "ocaml/test-bootstrap", Language: "ocaml"},
		{Name: "dart/historical-web", Language: "dart"},
		{Name: "swift/historical-web", Language: "swift"},
		{Name: "rust/twig-vm", Language: "rust"},
	}
	selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "all")
	if err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true, "rust/historical-web": true, "rust/historical-web-twig": true, "typescript/historical-web": true, "ruby/historical_web": true, "c/historical-web": true, "cpp/historical-web": true, "csharp/historical-web": true, "fsharp/historical-web": true, "java/historical-web": true, "kotlin/historical-web": true, "perl/historical-web": true, "lua/historical_web": true, "elixir/historical_web": true, "haskell/historical-web": true, "ocaml/historical-web": true, "dart/historical-web": true, "swift/historical-web": true}) {
		t.Fatalf("vector selection = %v, err %v; want all historical-web packages", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "rust"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"rust/historical-web": true, "rust/historical-web-twig": true}) {
		t.Fatalf("Rust-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ParagraphsPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTML 2.0 paragraphs selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestLinePath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("HTTP/1.0 request-line selection = %v, err %v; want Python only", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10StatusLinePath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("HTTP/1.0 status-line selection = %v, err %v; want Python only", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10StatusLinePath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only status-line selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10StatusLinePath}, packages, "go"); err != nil || len(selected) != 0 {
		t.Fatalf("Go status-line selection = %v, err %v; want none", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10StatusLinePath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Python status-line consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ListsPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTML 2.0 lists selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ListsPath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only HTML 2.0 lists selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ListsPath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTML 2.0 lists selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ListsPath}, packages[1:], "python"); err == nil {
		t.Fatal("missing Python HTML 2.0 lists consumer must fail closed")
	}

	for _, changed := range []string{
		historicalWebHTTP10StatusLinePath + ".bak",
		historicalWebHTML2ListsPath + ".bak",
		"code/specs/fixtures/historical-web-html2-lists-v1/README.md",
		"code/specs/fixtures/historical-web-html2-lists-v2/vectors.json",
		"code/specs/fixtures/historical-web-html2-lists-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-html2-lists-v1\vectors.json`,
		"code/specs/fixtures/historical-web-http10-status-line-v1/README.md",
		"code/specs/fixtures/historical-web-http10-status-line-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-status-line-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-status-line-v1\vectors.json`,
	} {
		if isHistoricalWebPythonInput(changed) {
			t.Errorf("Python predicate accepted status-line lookalike %q", changed)
		}
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("status-line lookalike %q selected %v, err %v; want none", changed, selected, err)
		}
	}

	for _, changed := range []string{
		historicalWebVectorsPath + ".bak",
		"code/specs/fixtures/historical-web-v1",
		"code/specs/fixtures/historical-web-v1/README.md",
		"code/specs/fixtures/historical-web-v2/vectors.json",
		`code\specs\fixtures\historical-web-v1\vectors.json`,
	} {
		if isHistoricalWebVectors(changed) {
			t.Errorf("predicate accepted lookalike %q", changed)
		}
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("lookalike %q selected %v, err %v; want none", changed, selected, err)
		}
	}

	wantInputs := []string{historicalWebVectorsPath, historicalWebHTML2ParagraphsPath, historicalWebHTTP10RequestLinePath, historicalWebHTTP10StatusLinePath, historicalWebHTML2ListsPath}
	wantKilnInputs := []string{historicalWebHTML2ListsPath, historicalWebHTML2ParagraphsPath, historicalWebHTTP10RequestLinePath, historicalWebHTTP10StatusLinePath, historicalWebVectorsPath}
	if got := repositoryInputsForPackage("python/historical-web"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("fallback hash inputs = %v; want %v", got, wantInputs)
	}
	mutableInputs := repositoryInputsForPackage("python/historical-web")
	mutableInputs[0] = "mutated"
	if got := repositoryInputsForPackage("python/historical-web"); !reflect.DeepEqual(got, wantInputs) {
		t.Fatalf("mutating returned fallback inputs changed the registered paths: %v", got)
	}
	inputs := repositoryInputsForPackage("python/historical-web")
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "python", "historical-web")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "marker.py"), []byte("# package\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	vector := filepath.Join(root, filepath.FromSlash(historicalWebVectorsPath))
	if err := os.MkdirAll(filepath.Dir(vector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(vector, []byte("initial\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	paragraphVector := filepath.Join(root, filepath.FromSlash(historicalWebHTML2ParagraphsPath))
	if err := os.MkdirAll(filepath.Dir(paragraphVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(paragraphVector, []byte("initial paragraphs\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	http10Vector := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10RequestLinePath))
	if err := os.MkdirAll(filepath.Dir(http10Vector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(http10Vector, []byte("initial HTTP/1.0\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	statusLineVector := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10StatusLinePath))
	if err := os.MkdirAll(filepath.Dir(statusLineVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(statusLineVector, []byte("initial HTTP/1.0 status line\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	listsVector := filepath.Join(root, filepath.FromSlash(historicalWebHTML2ListsPath))
	if err := os.MkdirAll(filepath.Dir(listsVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(listsVector, []byte("initial HTML 2.0 lists\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	pkg := discovery.Package{Name: "python/historical-web", Language: "python", Path: packageRoot}
	before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(statusLineVector, []byte("changed HTTP/1.0 status line\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing HTTP/1.0 status-line vectors.json did not change the package hash")
	}
	before, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(listsVector, []byte("changed HTML 2.0 lists\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing HTML 2.0 list vectors.json did not change the package hash")
	}

	checkout := toolchainFixtureRepoRoot(t)
	twigVMRoot := t.TempDir()
	packages[0].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/python/historical-web"))
	packages[1].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/go/historical-web"))
	packages[2].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/rust/historical-web"))
	packages[3].Path = filepath.Join(twigVMRoot, "rust", "historical-web-twig")
	packages[4].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/typescript/historical-web"))
	packages[5].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/rust/test-bootstrap"))
	packages[6].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/typescript/test-bootstrap"))
	packages[7].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/ruby/historical_web"))
	packages[8].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/ruby/test_bootstrap"))
	packages[9].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/c/historical-web"))
	packages[10].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/c/iso-harness"))
	packages[11].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/c/test-bootstrap"))
	packages[12].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/c/bounded-json"))
	packages[13].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/cpp/historical-web"))
	packages[14].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/cpp/bounded-json"))
	packages[15].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/cpp/test-bootstrap"))
	packages[16].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/csharp/historical-web"))
	packages[17].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/csharp/test-bootstrap"))
	packages[18].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/fsharp/historical-web"))
	packages[19].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/fsharp/test-bootstrap"))
	packages[20].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/java/historical-web"))
	packages[21].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/java/test-bootstrap"))
	packages[22].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/kotlin/historical-web"))
	packages[23].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/kotlin/test-bootstrap"))
	packages[24].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/perl/historical-web"))
	packages[25].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/perl/test-bootstrap"))
	packages[26].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/lua/historical_web"))
	packages[27].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/lua/test_bootstrap"))
	packages[28].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/elixir/historical_web"))
	packages[29].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/haskell/historical-web"))
	packages[30].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/ocaml/historical-web"))
	packages[31].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/ocaml/test-bootstrap"))
	packages[32].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/dart/historical-web"))
	packages[33].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/swift/historical-web"))
	// Keep the synthetic Kiln graph focused on the host dependency edge; the
	// real Rust VM's much larger Cargo dependency tree is checked separately.
	twigHostRoot := filepath.Join(twigVMRoot, "rust", "historical-web-twig")
	twigVMPackageRoot := filepath.Join(twigVMRoot, "rust", "twig-vm")
	if err := os.MkdirAll(twigHostRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.MkdirAll(twigVMPackageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(twigHostRoot, "Cargo.toml"), []byte("[package]\nname = \"historical-web-twig\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dev-dependencies]\ntwig-vm = { path = \"../twig-vm\" }\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(twigVMPackageRoot, "Cargo.toml"), []byte("[package]\nname = \"twig-vm\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	packages[34].Path = twigVMPackageRoot
	graph, err := buildKilnLegacyGraph(packages, checkout)
	if err != nil {
		t.Fatalf("build Kiln graph: %v", err)
	}
	foundPython, foundTwigHost := false, false
	for _, node := range graph.Packages {
		switch node.Name {
		case "python/historical-web":
			if !reflect.DeepEqual(node.RepoInputs, wantKilnInputs) || len(node.RepoInputGlobs) != 0 || node.RepoInputsUnknown {
				t.Fatalf("Python Kiln inputs = %v, globs = %v, unknown = %v; want %v", node.RepoInputs, node.RepoInputGlobs, node.RepoInputsUnknown, wantKilnInputs)
			}
			foundPython = true
		case "rust/historical-web-twig":
			want := []string{historicalWebTwigHTTP09SourcePath, historicalWebVectorsPath}
			if !reflect.DeepEqual(node.RepoInputs, want) || len(node.RepoInputGlobs) != 0 || node.RepoInputsUnknown || !reflect.DeepEqual(node.DevDeps, []string{"rust/twig-vm"}) {
				t.Fatalf("Twig host Kiln inputs = %v, globs = %v, unknown = %v, dev deps = %v; want inputs %v and rust/twig-vm dev dependency", node.RepoInputs, node.RepoInputGlobs, node.RepoInputsUnknown, node.DevDeps, want)
			}
			foundTwigHost = true
		case "rust/twig-vm":
			if len(node.RepoInputs) != 0 {
				t.Fatalf("Twig VM unexpectedly owns HWEB fixture inputs: %v", node.RepoInputs)
			}
		}
	}
	if !foundPython || !foundTwigHost {
		t.Fatalf("Kiln graph missing consumers: Python=%v Twig host=%v", foundPython, foundTwigHost)
	}
}
