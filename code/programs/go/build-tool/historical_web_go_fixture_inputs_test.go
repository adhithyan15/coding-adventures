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
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DocumentShellPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true, "python/historical-web": true}) {
		t.Fatalf("HTML 2.0 document-shell selection = %v, err %v; want Go and Python", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DocumentShellPath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTML 2.0 document-shell selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DocumentShellPath}, packages[:1], "all"); err == nil {
		t.Fatal("missing Python document-shell consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DocumentShellPath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Go document-shell consumer must fail closed")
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
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestLinePath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTTP/1.0 request-line fixture selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestLinePath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTTP/1.0 request-line selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestLinePath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Go HTTP/1.0 request-line consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10StatusLinePath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTTP/1.0 status-line fixture selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10StatusLinePath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTTP/1.0 status-line selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10StatusLinePath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Go HTTP/1.0 status-line consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderFieldLinePath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTTP/1.0 header-field fixture selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderFieldLinePath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTTP/1.0 header-field selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderFieldLinePath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Go HTTP/1.0 header-field consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderBlockPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTTP/1.0 header-block fixture selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderBlockPath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTTP/1.0 header-block selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderBlockPath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Go HTTP/1.0 header-block consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ResponseHeadPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTTP/1.0 response-head fixture selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ResponseHeadPath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTTP/1.0 response-head selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ResponseHeadPath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Go HTTP/1.0 response-head consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ContentLengthPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTTP/1.0 Content-Length fixture selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ContentLengthPath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTTP/1.0 Content-Length selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ContentLengthPath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Go HTTP/1.0 Content-Length consumer must fail closed")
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
		historicalWebHTTP10RequestLinePath + ".bak",
		"code/specs/fixtures/historical-web-http10-request-line-v1/README.md",
		"code/specs/fixtures/historical-web-http10-request-line-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-request-line-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-request-line-v1\vectors.json`,
		historicalWebHTTP10StatusLinePath + ".bak",
		"code/specs/fixtures/historical-web-http10-status-line-v1/README.md",
		"code/specs/fixtures/historical-web-http10-status-line-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-status-line-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-status-line-v1\vectors.json`,
		historicalWebHTTP10HeaderFieldLinePath + ".bak",
		"code/specs/fixtures/historical-web-http10-header-field-line-v1/README.md",
		"code/specs/fixtures/historical-web-http10-header-field-line-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-header-field-line-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-header-field-line-v1\vectors.json`,
		historicalWebHTTP10HeaderBlockPath + ".bak",
		"code/specs/fixtures/historical-web-http10-header-block-v1/README.md",
		"code/specs/fixtures/historical-web-http10-header-block-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-header-block-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-header-block-v1\vectors.json`,
		historicalWebHTTP10ResponseHeadPath + ".bak",
		"code/specs/fixtures/historical-web-http10-response-head-v1/README.md",
		"code/specs/fixtures/historical-web-http10-response-head-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-response-head-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-response-head-v1\vectors.json`,
		historicalWebHTTP10ContentLengthPath + ".bak",
		"code/specs/fixtures/historical-web-http10-content-length-v1/README.md",
		"code/specs/fixtures/historical-web-http10-content-length-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-content-length-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-content-length-v1\vectors.json`,
		historicalWebHTML2DocumentShellPath + ".bak",
		"code/specs/fixtures/historical-web-html2-document-shell-v1/README.md",
		"code/specs/fixtures/historical-web-html2-document-shell-v2/vectors.json",
		"code/specs/fixtures/historical-web-html2-document-shell-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-html2-document-shell-v1\vectors.json`,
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
	wantGoInputs := []string{historicalWebVectorsPath, historicalWebHTML2ParagraphsPath, historicalWebHTML2ListsPath, historicalWebHTTP10RequestLinePath, historicalWebHTTP10StatusLinePath, historicalWebHTTP10HeaderFieldLinePath, historicalWebHTTP10HeaderBlockPath, historicalWebHTTP10ResponseHeadPath, historicalWebHTTP10ContentLengthPath, historicalWebHTML2DocumentShellPath}
	if !reflect.DeepEqual(inputs, wantGoInputs) {
		t.Fatalf("fallback hash inputs = %v; want %v", inputs, wantGoInputs)
	}
	mutableGoInputs := repositoryInputsForPackage("go/historical-web")
	mutableGoInputs[0] = "mutated"
	if got := repositoryInputsForPackage("go/historical-web"); !reflect.DeepEqual(got, wantGoInputs) {
		t.Fatalf("mutating returned Go fallback inputs changed the registered paths: %v", got)
	}
	rustInputs := repositoryInputsForPackage("rust/historical-web")
	if !reflect.DeepEqual(rustInputs, []string{historicalWebVectorsPath, historicalWebHTML2ParagraphsPath}) {
		t.Fatalf("Rust fallback hash inputs = %v; want HWEB-00 and HWEB-06 vectors", rustInputs)
	}
	mutableRustInputs := repositoryInputsForPackage("rust/historical-web")
	mutableRustInputs[0] = "mutated"
	if got := repositoryInputsForPackage("rust/historical-web"); !reflect.DeepEqual(got, rustInputs) {
		t.Fatalf("mutating returned Rust fallback inputs changed registered paths: %v", got)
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
	documentShell := filepath.Join(root, filepath.FromSlash(historicalWebHTML2DocumentShellPath))
	if err := os.MkdirAll(filepath.Dir(documentShell), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(documentShell, []byte("initial document shell\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	requestLine := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10RequestLinePath))
	if err := os.MkdirAll(filepath.Dir(requestLine), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(requestLine, []byte("initial request line\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	statusLineVector := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10StatusLinePath))
	if err := os.MkdirAll(filepath.Dir(statusLineVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(statusLineVector, []byte("initial status line\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	headerFieldLineVector := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10HeaderFieldLinePath))
	if err := os.MkdirAll(filepath.Dir(headerFieldLineVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(headerFieldLineVector, []byte("initial header field line\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	headerBlockVector := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10HeaderBlockPath))
	if err := os.MkdirAll(filepath.Dir(headerBlockVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(headerBlockVector, []byte("initial header block\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	responseHeadVector := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10ResponseHeadPath))
	if err := os.MkdirAll(filepath.Dir(responseHeadVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(responseHeadVector, []byte("initial response head\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	contentLengthVector := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10ContentLengthPath))
	if err := os.MkdirAll(filepath.Dir(contentLengthVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(contentLengthVector, []byte("initial Content-Length value\n"), 0o644); err != nil {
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
	beforeDocumentShell, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(documentShell, []byte("changed document shell\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterDocumentShell, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeDocumentShell == afterDocumentShell {
		t.Fatal("editing HWEB-28 vectors.json did not change the Go package hash")
	}
	beforeRequestLine, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(requestLine, []byte("changed request line\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterRequestLine, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeRequestLine == afterRequestLine {
		t.Fatal("editing HWEB-08 vectors.json did not change the Go package hash")
	}
	beforeStatusLine, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(statusLineVector, []byte("changed status line\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterStatusLine, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeStatusLine == afterStatusLine {
		t.Fatal("editing HWEB23 vectors.json did not change the Go package hash")
	}
	beforeHeaderFieldLine, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(headerFieldLineVector, []byte("changed header field line\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterHeaderFieldLine, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeHeaderFieldLine == afterHeaderFieldLine {
		t.Fatal("editing HWEB29 vectors.json did not change the Go package hash")
	}
	beforeHeaderBlock, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(headerBlockVector, []byte("changed header block\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterHeaderBlock, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeHeaderBlock == afterHeaderBlock {
		t.Fatal("editing HWEB30 vectors.json did not change the Go package hash")
	}
	beforeResponseHead, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(responseHeadVector, []byte("changed response head\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterResponseHead, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeResponseHead == afterResponseHead {
		t.Fatal("editing HWEB31 vectors.json did not change the Go package hash")
	}
	beforeContentLength, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(contentLengthVector, []byte("changed Content-Length value\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	afterContentLength, err := hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if beforeContentLength == afterContentLength {
		t.Fatal("editing HWEB38 vectors.json did not change the Go package hash")
	}

	// Build a single synthetic checkout root in t.TempDir() so every package
	// path shares the same drive and root as repoRoot on Windows CI (where the
	// real checkout is on D:\ and %TEMP% is on C:\), while keeping the Cargo
	// graph focused on the rust/historical-web-twig -> rust/twig-vm edge.
	kilnRoot := t.TempDir()
	for i := range packages {
		packages[i].Path = filepath.Join(kilnRoot, "code", "packages", filepath.FromSlash(packages[i].Name))
		if err := os.MkdirAll(packages[i].Path, 0o755); err != nil {
			t.Fatal(err)
		}
		if packages[i].Name == "go/historical-web" {
			if err := os.WriteFile(filepath.Join(packages[i].Path, "BUILD_windows"), []byte("echo windows build\n"), 0o644); err != nil {
				t.Fatal(err)
			}
		}
	}
	twigVMRoot := filepath.Join(kilnRoot, "code", "packages", "rust", "twig-vm")
	twigHostRoot := filepath.Join(kilnRoot, "code", "packages", "rust", "historical-web-twig")
	if err := os.WriteFile(filepath.Join(twigVMRoot, "Cargo.toml"), []byte("[package]\nname = \"twig-vm\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(twigHostRoot, "Cargo.toml"), []byte("[package]\nname = \"historical-web-twig\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dev-dependencies]\ntwig-vm = { path = \"../twig-vm\" }\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	graph, err := buildKilnLegacyGraph(packages, kilnRoot)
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
			wantNodeInputs = []string{historicalWebHTML2DocumentShellPath, historicalWebHTML2ListsPath, historicalWebHTML2ParagraphsPath, historicalWebHTTP10ContentLengthPath, historicalWebHTTP10HeaderBlockPath, historicalWebHTTP10HeaderFieldLinePath, historicalWebHTTP10RequestLinePath, historicalWebHTTP10ResponseHeadPath, historicalWebHTTP10StatusLinePath, historicalWebVectorsPath}
		} else if node.Name == "rust/historical-web" {
			wantNodeInputs = []string{historicalWebHTML2ParagraphsPath, historicalWebVectorsPath}
		}
		if !reflect.DeepEqual(node.RepoInputs, wantNodeInputs) || len(node.RepoInputGlobs) != 0 || node.RepoInputsUnknown {
			t.Fatalf("Kiln inputs for %s = %v, globs = %v, unknown = %v; want %v", node.Name, node.RepoInputs, node.RepoInputGlobs, node.RepoInputsUnknown, wantNodeInputs)
		}
		if node.Name == "go/historical-web" {
			if node.BuildFiles["windows"] == nil || *node.BuildFiles["windows"] != "BUILD_windows" {
				t.Fatalf("Go historical-web Windows build file = %v; want BUILD_windows", node.BuildFiles["windows"])
			}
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
