package main

import (
	"os"
	"path/filepath"
	"reflect"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/hasher"
)

func TestGoHistoricalWebVectorsSelectionHashAndKilnInputsAreExact(t *testing.T) {
	packages := []discovery.Package{
		{Name: "go/historical-web", Language: "go"},
		{Name: "python/historical-web", Language: "python"},
		{Name: "rust/historical-web", Language: "rust"},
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
		{Name: "rust/historical-web-twig", Language: "rust"},
	}
	selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "all")
	if err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true, "python/historical-web": true, "rust/historical-web": true, "rust/historical-web-twig": true, "typescript/historical-web": true, "ruby/historical_web": true, "c/historical-web": true, "cpp/historical-web": true, "csharp/historical-web": true, "fsharp/historical-web": true, "java/historical-web": true, "kotlin/historical-web": true, "perl/historical-web": true, "lua/historical_web": true, "elixir/historical_web": true, "haskell/historical-web": true, "ocaml/historical-web": true, "dart/historical-web": true, "swift/historical-web": true}) {
		t.Fatalf("all-language vector selection = %v, err %v; want all historical-web packages", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ParagraphsPath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTML 2.0 paragraphs selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ParagraphsPath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Go HWEB-06 consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ListsPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HWEB-26/HWEB-27 list fixture selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ListsPath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTML 2.0 lists selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ListsPath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only HTML 2.0 lists selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ListsPath}, packages, "rust"); err != nil || len(selected) != 0 {
		t.Fatalf("Rust HTML 2.0 lists selection = %v, err %v; want none", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ListsPath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Go HWEB-27 consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestLinePath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("HTTP/1.0 fixture selection = %v, err %v; want Python only", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "rust"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"rust/historical-web": true, "rust/historical-web-twig": true}) {
		t.Fatalf("Rust-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "typescript"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"typescript/historical-web": true}) {
		t.Fatalf("TypeScript-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "ruby"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"ruby/historical_web": true}) {
		t.Fatalf("Ruby-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "c"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"c/historical-web": true}) {
		t.Fatalf("C-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "cpp"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"cpp/historical-web": true}) {
		t.Fatalf("C++-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "csharp"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"csharp/historical-web": true}) {
		t.Fatalf("C#-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "fsharp"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"fsharp/historical-web": true}) {
		t.Fatalf("F#-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "java"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"java/historical-web": true}) {
		t.Fatalf("Java-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "kotlin"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"kotlin/historical-web": true}) {
		t.Fatalf("Kotlin-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "perl"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"perl/historical-web": true}) {
		t.Fatalf("Perl-only vector selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebVectorsPath}, packages, "lua"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"lua/historical_web": true}) {
		t.Fatalf("Lua-only vector selection = %v, err %v", selected, err)
	}

	for _, changed := range []string{
		historicalWebHTML2ParagraphsPath + ".bak",
		historicalWebHTML2ListsPath + ".bak",
		"code/specs/fixtures/historical-web-html2-lists-v1/README.md",
		"code/specs/fixtures/historical-web-html2-lists-v2/vectors.json",
		"code/specs/fixtures/historical-web-html2-lists-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-html2-lists-v1\vectors.json`,
		"code/specs/fixtures/historical-web-html2-paragraphs-v1/README.md",
		"code/specs/fixtures/historical-web-html2-paragraphs-v2/vectors.json",
		historicalWebHTTP10RequestLinePath,
		`code\specs\fixtures\historical-web-html2-paragraphs-v1\vectors.json`,
	} {
		if isHistoricalWebGoInput(changed) {
			t.Errorf("Go predicate accepted HWEB-06/HWEB-27 lookalike or unrelated fixture %q", changed)
		}
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil || selected["go/historical-web"] {
			t.Errorf("Go HWEB-06/HWEB-27 lookalike or unrelated fixture %q selected %v, err %v", changed, selected, err)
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

	inputs := repositoryInputsForPackage("go/historical-web")
	wantGoInputs := []string{historicalWebVectorsPath, historicalWebHTML2ParagraphsPath, historicalWebHTML2ListsPath}
	if !reflect.DeepEqual(inputs, wantGoInputs) {
		t.Fatalf("fallback hash inputs = %v; want %v", inputs, wantGoInputs)
	}
	mutableInputs := repositoryInputsForPackage("go/historical-web")
	mutableInputs[0] = "mutated"
	if got := repositoryInputsForPackage("go/historical-web"); !reflect.DeepEqual(got, wantGoInputs) {
		t.Fatalf("mutating returned fallback inputs changed the registered paths: %v", got)
	}
	rustInputs := repositoryInputsForPackage("rust/historical-web")
	if !reflect.DeepEqual(rustInputs, []string{historicalWebVectorsPath}) {
		t.Fatalf("Rust fallback hash inputs = %v; want exactly vectors.json", rustInputs)
	}
	tsInputs := repositoryInputsForPackage("typescript/historical-web")
	if !reflect.DeepEqual(tsInputs, []string{historicalWebVectorsPath}) {
		t.Fatalf("TypeScript fallback hash inputs = %v; want exactly vectors.json", tsInputs)
	}
	rubyInputs := repositoryInputsForPackage("ruby/historical_web")
	if !reflect.DeepEqual(rubyInputs, []string{historicalWebVectorsPath}) {
		t.Fatalf("Ruby fallback hash inputs = %v; want exactly vectors.json", rubyInputs)
	}
	cInputs := repositoryInputsForPackage("c/historical-web")
	if !reflect.DeepEqual(cInputs, []string{historicalWebVectorsPath}) {
		t.Fatalf("C fallback hash inputs = %v; want exactly vectors.json", cInputs)
	}
	cppInputs := repositoryInputsForPackage("cpp/historical-web")
	if !reflect.DeepEqual(cppInputs, []string{historicalWebVectorsPath}) {
		t.Fatalf("C++ fallback hash inputs = %v; want exactly vectors.json", cppInputs)
	}
	csharpInputs := repositoryInputsForPackage("csharp/historical-web")
	if !reflect.DeepEqual(csharpInputs, []string{historicalWebVectorsPath}) {
		t.Fatalf("C# fallback hash inputs = %v; want exactly vectors.json", csharpInputs)
	}
	fsharpInputs := repositoryInputsForPackage("fsharp/historical-web")
	if !reflect.DeepEqual(fsharpInputs, []string{historicalWebVectorsPath}) {
		t.Fatalf("F# fallback hash inputs = %v; want exactly vectors.json", fsharpInputs)
	}
	javaInputs := repositoryInputsForPackage("java/historical-web")
	if !reflect.DeepEqual(javaInputs, []string{historicalWebVectorsPath}) {
		t.Fatalf("Java fallback hash inputs = %v; want exactly vectors.json", javaInputs)
	}
	kotlinInputs := repositoryInputsForPackage("kotlin/historical-web")
	if !reflect.DeepEqual(kotlinInputs, []string{historicalWebVectorsPath}) {
		t.Fatalf("Kotlin fallback hash inputs = %v; want exactly vectors.json", kotlinInputs)
	}
	perlInputs := repositoryInputsForPackage("perl/historical-web")
	if !reflect.DeepEqual(perlInputs, []string{historicalWebVectorsPath}) {
		t.Fatalf("Perl fallback hash inputs = %v; want exactly vectors.json", perlInputs)
	}
	luaInputs := repositoryInputsForPackage("lua/historical_web")
	if !reflect.DeepEqual(luaInputs, []string{historicalWebVectorsPath}) {
		t.Fatalf("Lua fallback hash inputs = %v; want exactly vectors.json", luaInputs)
	}
	root := t.TempDir()
	packageRoot := filepath.Join(root, "code", "packages", "go", "historical-web")
	if err := os.MkdirAll(packageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(packageRoot, "marker.go"), []byte("package historicalweb\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	vector := filepath.Join(root, filepath.FromSlash(historicalWebVectorsPath))
	if err := os.MkdirAll(filepath.Dir(vector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(vector, []byte("initial\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	paragraphs := filepath.Join(root, filepath.FromSlash(historicalWebHTML2ParagraphsPath))
	if err := os.MkdirAll(filepath.Dir(paragraphs), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(paragraphs, []byte("initial paragraphs\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	lists := filepath.Join(root, filepath.FromSlash(historicalWebHTML2ListsPath))
	if err := os.MkdirAll(filepath.Dir(lists), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(lists, []byte("initial HTML 2.0 lists\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	pkg := discovery.Package{Name: "go/historical-web", Language: "go", Path: packageRoot}
	before, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(vector, []byte("changed\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterVectors, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == afterVectors {
		t.Fatal("editing HWEB-00 vectors.json did not change the Go package hash")
	}
	if err := os.WriteFile(vector, []byte("initial\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	beforeParagraphs, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(paragraphs, []byte("changed paragraphs\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterParagraphs, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeParagraphs == afterParagraphs {
		t.Fatal("editing HWEB-06 vectors.json did not change the Go package hash")
	}
	beforeLists, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(lists, []byte("changed HTML 2.0 lists\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterLists, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeLists == afterLists {
		t.Fatal("editing HWEB-27 vectors.json did not change the Go package hash")
	}

	checkout := toolchainFixtureRepoRoot(t)
	packages[0].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/go/historical-web"))
	packages[1].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/python/historical-web"))
	packages[2].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/rust/historical-web"))
	packages[3].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/typescript/historical-web"))
	packages[4].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/rust/test-bootstrap"))
	packages[5].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/typescript/test-bootstrap"))
	packages[6].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/ruby/historical_web"))
	packages[7].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/ruby/test_bootstrap"))
	packages[8].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/c/historical-web"))
	packages[9].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/c/iso-harness"))
	packages[10].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/c/test-bootstrap"))
	packages[11].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/c/bounded-json"))
	packages[12].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/cpp/historical-web"))
	packages[13].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/cpp/bounded-json"))
	packages[14].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/cpp/test-bootstrap"))
	packages[15].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/csharp/historical-web"))
	packages[16].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/csharp/test-bootstrap"))
	packages[17].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/fsharp/historical-web"))
	packages[18].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/fsharp/test-bootstrap"))
	packages[19].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/java/historical-web"))
	packages[20].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/java/test-bootstrap"))
	packages[21].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/kotlin/historical-web"))
	packages[22].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/kotlin/test-bootstrap"))
	packages[23].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/perl/historical-web"))
	packages[24].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/perl/test-bootstrap"))
	packages[25].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/lua/historical_web"))
	packages[26].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/lua/test_bootstrap"))
	packages[27].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/elixir/historical_web"))
	packages[28].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/haskell/historical-web"))
	packages[29].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/ocaml/historical-web"))
	packages[30].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/ocaml/test-bootstrap"))
	packages[31].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/dart/historical-web"))
	packages[32].Path = filepath.Join(checkout, filepath.FromSlash("code/packages/swift/historical-web"))
	// Use a minimal synthetic Cargo pair here. The dedicated host test covers
	// the real workspace dependency graph; this test checks the broad fixture
	// selection without expanding the graph to every Rust dependency.
	twigRoot := t.TempDir()
	twigVMRoot := filepath.Join(twigRoot, "rust", "twig-vm")
	twigHostRoot := filepath.Join(twigRoot, "rust", "historical-web-twig")
	for _, dir := range []string{twigVMRoot, twigHostRoot} {
		if err := os.MkdirAll(dir, 0o755); err != nil {
			t.Fatal(err)
		}
	}
	if err := os.WriteFile(filepath.Join(twigVMRoot, "Cargo.toml"), []byte("[package]\nname = \"twig-vm\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(twigHostRoot, "Cargo.toml"), []byte("[package]\nname = \"historical-web-twig\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dev-dependencies]\ntwig-vm = { path = \"../twig-vm\" }\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	packages[33].Path = twigVMRoot
	packages[34].Path = twigHostRoot
	graph, err := buildKilnLegacyGraph(packages, checkout)
	if err != nil {
		t.Fatalf("build Kiln graph: %v", err)
	}
	foundGo, foundRust, foundTypeScript, foundRuby, foundC, foundCPP, foundCSharp, foundFSharp, foundJava, foundKotlin, foundPerl, foundLua, foundElixir := false, false, false, false, false, false, false, false, false, false, false, false, false
	for _, node := range graph.Packages {
		if node.Name != "go/historical-web" && node.Name != "rust/historical-web" && node.Name != "typescript/historical-web" && node.Name != "ruby/historical_web" && node.Name != "c/historical-web" && node.Name != "cpp/historical-web" && node.Name != "csharp/historical-web" && node.Name != "fsharp/historical-web" && node.Name != "java/historical-web" && node.Name != "kotlin/historical-web" && node.Name != "perl/historical-web" && node.Name != "lua/historical_web" && node.Name != "elixir/historical_web" {
			continue
		}
		wantNodeInputs := []string{historicalWebVectorsPath}
		if node.Name == "go/historical-web" {
			wantNodeInputs = []string{historicalWebHTML2ListsPath, historicalWebHTML2ParagraphsPath, historicalWebVectorsPath}
		}
		if !reflect.DeepEqual(node.RepoInputs, wantNodeInputs) || len(node.RepoInputGlobs) != 0 || node.RepoInputsUnknown {
			t.Fatalf("Kiln inputs for %s = %v, globs = %v, unknown = %v; want %v", node.Name, node.RepoInputs, node.RepoInputGlobs, node.RepoInputsUnknown, wantNodeInputs)
		}
		if node.Name == "go/historical-web" {
			foundGo = true
		} else if node.Name == "rust/historical-web" {
			foundRust = true
		} else if node.Name == "typescript/historical-web" {
			foundTypeScript = true
		} else if node.Name == "ruby/historical_web" {
			foundRuby = true
		} else if node.Name == "c/historical-web" {
			foundC = true
		} else if node.Name == "cpp/historical-web" {
			foundCPP = true
		} else if node.Name == "csharp/historical-web" {
			foundCSharp = true
		} else if node.Name == "fsharp/historical-web" {
			foundFSharp = true
		} else if node.Name == "java/historical-web" {
			foundJava = true
		} else if node.Name == "kotlin/historical-web" {
			foundKotlin = true
		} else if node.Name == "perl/historical-web" {
			foundPerl = true
		} else if node.Name == "lua/historical_web" {
			foundLua = true
		} else {
			foundElixir = true
		}
	}
	if !foundGo || !foundRust || !foundTypeScript || !foundRuby || !foundC || !foundCPP || !foundCSharp || !foundFSharp || !foundJava || !foundKotlin || !foundPerl || !foundLua || !foundElixir {
		t.Fatalf("Kiln graph missing historical-web nodes: Go=%v Rust=%v TypeScript=%v Ruby=%v C=%v C++=%v C#=%v F#=%v Java=%v Kotlin=%v Perl=%v Lua=%v Elixir=%v", foundGo, foundRust, foundTypeScript, foundRuby, foundC, foundCPP, foundCSharp, foundFSharp, foundJava, foundKotlin, foundPerl, foundLua, foundElixir)
	}
}

func TestGoHistoricalWebHTML2ListsInputSelectsWindowsRecipe(t *testing.T) {
	checkout := toolchainFixtureRepoRoot(t)
	packages := []discovery.Package{
		{Name: "go/historical-web", Language: "go", Path: filepath.Join(checkout, filepath.FromSlash("code/packages/go/historical-web"))},
		{Name: "python/historical-web", Language: "python", Path: filepath.Join(checkout, filepath.FromSlash("code/packages/python/historical-web"))},
	}
	windowsPackages := packagesForPlatform(packages, "windows")
	selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ListsPath}, windowsPackages, "all")
	wantSelected := map[string]bool{"go/historical-web": true, "python/historical-web": true}
	if err != nil || !reflect.DeepEqual(selected, wantSelected) {
		t.Fatalf("Windows HWEB-26/HWEB-27 direct selection = %v, err %v; want Python and Go", selected, err)
	}
	var windowsGoPackage *discovery.Package
	for i := range windowsPackages {
		if windowsPackages[i].Name == "go/historical-web" {
			windowsGoPackage = &windowsPackages[i]
			break
		}
	}
	if windowsGoPackage == nil {
		t.Fatal("Windows discovery is missing go/historical-web")
	}
	windowsBuild := discovery.GetBuildFileForPlatform(windowsGoPackage.Path, "windows")
	if filepath.Base(windowsBuild) != "BUILD_windows" {
		t.Fatalf("Windows Go package build file = %q; want BUILD_windows", windowsBuild)
	}
	contents, err := os.ReadFile(windowsBuild)
	if err != nil {
		t.Fatal(err)
	}
	if windowsGoPackage.BuildContent != string(contents) || !reflect.DeepEqual(windowsGoPackage.BuildCommands, discovery.ReadLines(windowsBuild)) {
		t.Fatal("Windows list-fixture selection did not retain the Go package's BUILD_windows recipe")
	}
}
