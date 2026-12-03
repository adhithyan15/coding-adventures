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
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DecimalReferencesPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("HTML 2.0 decimal-reference selection = %v, err %v; want Python only", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DecimalReferencesPath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only HTML 2.0 decimal-reference selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DecimalReferencesPath}, packages, "go"); err != nil || len(selected) != 0 {
		t.Fatalf("Go HTML 2.0 decimal-reference selection = %v, err %v; want none", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DecimalReferencesPath}, packages, "rust"); err != nil || len(selected) != 0 {
		t.Fatalf("Rust HTML 2.0 decimal-reference selection = %v, err %v; want none", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DecimalReferencesPath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Python HTML 2.0 decimal-reference consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ParagraphsPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true, "rust/historical-web": true}) {
		t.Fatalf("HTML 2.0 paragraphs selection = %v, err %v; want Python, Go, and Rust", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ParagraphsPath}, packages, "rust"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"rust/historical-web": true}) {
		t.Fatalf("Rust-only HTML 2.0 paragraphs selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ParagraphsPath}, packages[:2], "all"); err == nil {
		t.Fatal("missing Rust HWEB-06 consumer must fail closed")
	}
	if got, err := repositoryInputConsumersForChange([]string{historicalWebHTML2ParagraphsPath + ".bak"}, packages, "all"); err != nil || len(got) != 0 {
		t.Fatalf("HWEB-06 near-match selection = %v, err %v; want none", got, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestLinePath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTTP/1.0 request-line selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestLinePath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTTP/1.0 request-line selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestLinePath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only HTTP/1.0 request-line selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestLinePath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Go HTTP/1.0 request-line consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestLinePath}, packages[:1], "all"); err == nil {
		t.Fatal("missing Python HTTP/1.0 request-line consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10StatusLinePath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTTP/1.0 status-line selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10StatusLinePath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only status-line selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10StatusLinePath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only status-line selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10StatusLinePath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Python status-line consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10StatusLinePath}, packages[:1], "all"); err == nil {
		t.Fatal("missing Go status-line consumer must fail closed")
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
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DocumentShellPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTML 2.0 document-shell selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DocumentShellPath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only HTML 2.0 document-shell selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DocumentShellPath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only document-shell selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DocumentShellPath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Python HTML 2.0 document-shell consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTML2DocumentShellPath}, packages[:1], "all"); err == nil {
		t.Fatal("missing Go HTML 2.0 document-shell consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderFieldLinePath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTTP/1.0 header-field-line selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderFieldLinePath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only header-field-line selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderFieldLinePath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only header-field-line selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderFieldLinePath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Python header-field-line consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderFieldLinePath}, packages[:1], "all"); err == nil {
		t.Fatal("missing Go header-field-line consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderBlockPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTTP/1.0 header-block selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderBlockPath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only HTTP/1.0 header-block selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderBlockPath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTTP/1.0 header-block selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderBlockPath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Python HTTP/1.0 header-block consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10HeaderBlockPath}, packages[:1], "all"); err == nil {
		t.Fatal("missing Go HTTP/1.0 header-block consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ResponseHeadPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTTP/1.0 response-head selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ResponseHeadPath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only HTTP/1.0 response-head selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ResponseHeadPath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTTP/1.0 response-head selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ResponseHeadPath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Python HTTP/1.0 response-head consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ResponseHeadPath}, packages[:1], "all"); err == nil {
		t.Fatal("missing Go HTTP/1.0 response-head consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ContentLengthPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true, "go/historical-web": true}) {
		t.Fatalf("HTTP/1.0 Content-Length selection = %v, err %v; want Python and Go", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ContentLengthPath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only HTTP/1.0 Content-Length selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ContentLengthPath}, packages, "go"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"go/historical-web": true}) {
		t.Fatalf("Go-only HTTP/1.0 Content-Length selection = %v, err %v", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ContentLengthPath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Python HTTP/1.0 Content-Length consumer must fail closed")
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10ContentLengthPath}, packages[:1], "all"); err == nil {
		t.Fatal("missing Go HTTP/1.0 Content-Length consumer must fail closed")
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestHeadPath}, packages, "all"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("HTTP/1.0 request-head selection = %v, err %v; want Python only", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestHeadPath}, packages, "python"); err != nil || !reflect.DeepEqual(selected, map[string]bool{"python/historical-web": true}) {
		t.Fatalf("Python-only HTTP/1.0 request-head selection = %v, err %v", selected, err)
	}
	if selected, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestHeadPath}, packages, "go"); err != nil || len(selected) != 0 {
		t.Fatalf("Go HTTP/1.0 request-head selection = %v, err %v; want none", selected, err)
	}
	if _, err := repositoryInputConsumersForChange([]string{historicalWebHTTP10RequestHeadPath}, packages[1:], "all"); err == nil {
		t.Fatal("missing Python HTTP/1.0 request-head consumer must fail closed")
	}

	for _, changed := range []string{
		historicalWebHTTP10StatusLinePath + ".bak",
		historicalWebHTTP10HeaderFieldLinePath + ".bak",
		historicalWebHTTP10HeaderBlockPath + ".bak",
		historicalWebHTTP10ResponseHeadPath + ".bak",
		historicalWebHTTP10ContentLengthPath + ".bak",
		"code/specs/fixtures/historical-web-http10-content-length-v1/README.md",
		"code/specs/fixtures/historical-web-http10-content-length-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-content-length-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-content-length-v1\vectors.json`,
		historicalWebHTTP10RequestHeadPath + ".bak",
		"code/specs/fixtures/historical-web-http10-request-head-v1/README.md",
		"code/specs/fixtures/historical-web-http10-request-head-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-request-head-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-request-head-v1\vectors.json`,
		"code/specs/fixtures/historical-web-http10-response-head-v1/README.md",
		"code/specs/fixtures/historical-web-http10-response-head-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-response-head-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-response-head-v1\vectors.json`,
		"code/specs/fixtures/historical-web-http10-header-block-v1/README.md",
		"code/specs/fixtures/historical-web-http10-header-block-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-header-block-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-header-block-v1\vectors.json`,
		"code/specs/fixtures/historical-web-http10-header-field-line-v1/README.md",
		"code/specs/fixtures/historical-web-http10-header-field-line-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-header-field-line-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-header-field-line-v1\vectors.json`,
		historicalWebHTML2DocumentShellPath + ".bak",
		"code/specs/fixtures/historical-web-html2-document-shell-v1/README.md",
		"code/specs/fixtures/historical-web-html2-document-shell-v2/vectors.json",
		"code/specs/fixtures/historical-web-html2-document-shell-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-html2-document-shell-v1\vectors.json`,
		historicalWebHTML2ListsPath + ".bak",
		"code/specs/fixtures/historical-web-html2-lists-v1/README.md",
		"code/specs/fixtures/historical-web-html2-lists-v2/vectors.json",
		"code/specs/fixtures/historical-web-html2-lists-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-html2-lists-v1\vectors.json`,
		historicalWebHTML2DecimalReferencesPath + ".bak",
		"code/specs/fixtures/historical-web-html2-decimal-references-v1/README.md",
		"code/specs/fixtures/historical-web-html2-decimal-references-v2/vectors.json",
		"code/specs/fixtures/historical-web-html2-decimal-references-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-html2-decimal-references-v1\vectors.json`,
		"code/specs/fixtures/historical-web-http10-status-line-v1/README.md",
		"code/specs/fixtures/historical-web-http10-status-line-v2/vectors.json",
		"code/specs/fixtures/historical-web-http10-status-line-v1/vectors.json/extra",
		`code\specs\fixtures\historical-web-http10-status-line-v1\vectors.json`,
	} {
		if isHistoricalWebPythonInput(changed) {
			t.Errorf("Python predicate accepted fixture lookalike %q", changed)
		}
		selected, err := repositoryInputConsumersForChange([]string{changed}, packages, "all")
		if err != nil || len(selected) != 0 {
			t.Errorf("fixture lookalike %q selected %v, err %v; want none", changed, selected, err)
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

	wantInputs := []string{historicalWebVectorsPath, historicalWebHTML2ParagraphsPath, historicalWebHTTP10RequestLinePath, historicalWebHTTP10StatusLinePath, historicalWebHTML2ListsPath, historicalWebHTML2DocumentShellPath, historicalWebHTML2DecimalReferencesPath, historicalWebHTTP10HeaderFieldLinePath, historicalWebHTTP10HeaderBlockPath, historicalWebHTTP10ResponseHeadPath, historicalWebHTTP10ContentLengthPath, historicalWebHTTP10RequestHeadPath}
	wantKilnInputs := []string{historicalWebHTML2DecimalReferencesPath, historicalWebHTML2DocumentShellPath, historicalWebHTML2ListsPath, historicalWebHTML2ParagraphsPath, historicalWebHTTP10ContentLengthPath, historicalWebHTTP10HeaderBlockPath, historicalWebHTTP10HeaderFieldLinePath, historicalWebHTTP10RequestHeadPath, historicalWebHTTP10RequestLinePath, historicalWebHTTP10ResponseHeadPath, historicalWebHTTP10StatusLinePath, historicalWebVectorsPath}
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
	documentShellVector := filepath.Join(root, filepath.FromSlash(historicalWebHTML2DocumentShellPath))
	if err := os.MkdirAll(filepath.Dir(documentShellVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(documentShellVector, []byte("initial HTML 2.0 document shell\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	headerFieldLineVector := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10HeaderFieldLinePath))
	if err := os.MkdirAll(filepath.Dir(headerFieldLineVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(headerFieldLineVector, []byte("initial HTTP/1.0 header field line\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	headerBlockVector := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10HeaderBlockPath))
	if err := os.MkdirAll(filepath.Dir(headerBlockVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(headerBlockVector, []byte("initial HTTP/1.0 header block\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	responseHeadVector := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10ResponseHeadPath))
	if err := os.MkdirAll(filepath.Dir(responseHeadVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(responseHeadVector, []byte("initial HTTP/1.0 response head\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	contentLengthVector := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10ContentLengthPath))
	if err := os.MkdirAll(filepath.Dir(contentLengthVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(contentLengthVector, []byte("initial HTTP/1.0 Content-Length value\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	requestHeadVector := filepath.Join(root, filepath.FromSlash(historicalWebHTTP10RequestHeadPath))
	if err := os.MkdirAll(filepath.Dir(requestHeadVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(requestHeadVector, []byte("initial HTTP/1.0 request head\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	decimalReferencesVector := filepath.Join(root, filepath.FromSlash(historicalWebHTML2DecimalReferencesPath))
	if err := os.MkdirAll(filepath.Dir(decimalReferencesVector), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(decimalReferencesVector, []byte("initial HTML 2.0 decimal references\n"), 0o644); err != nil {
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
	before, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(documentShellVector, []byte("changed HTML 2.0 document shell\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing HTML 2.0 document-shell vectors.json did not change the package hash")
	}
	before, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(headerFieldLineVector, []byte("changed HTTP/1.0 header field line\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing HTTP/1.0 header-field-line vectors.json did not change the package hash")
	}
	before, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(headerBlockVector, []byte("changed HTTP/1.0 header block\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing HTTP/1.0 header-block vectors.json did not change the package hash")
	}
	before, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(responseHeadVector, []byte("changed HTTP/1.0 response head\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing HTTP/1.0 response-head vectors.json did not change the package hash")
	}
	before, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(contentLengthVector, []byte("changed HTTP/1.0 Content-Length value\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing HTTP/1.0 Content-Length vectors.json did not change the package hash")
	}
	before, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(requestHeadVector, []byte("changed HTTP/1.0 request head\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing HTTP/1.0 request-head vectors.json did not change the package hash")
	}
	before, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(decimalReferencesVector, []byte("changed HTML 2.0 decimal references\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err = hasher.HashPackageWithRepositoryInputs(pkg, root, inputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing HWEB-42 decimal-reference vectors.json did not change the Python package hash")
	}

	rustPackageRoot := filepath.Join(root, "code", "packages", "rust", "historical-web")
	if err := os.MkdirAll(rustPackageRoot, 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(rustPackageRoot, "marker.rs"), []byte("// package\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	rustPackage := discovery.Package{Name: "rust/historical-web", Language: "rust", Path: rustPackageRoot}
	rustInputs := repositoryInputsForPackage("rust/historical-web")
	before, err = hasher.HashPackageWithRepositoryInputs(rustPackage, root, rustInputs)
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(paragraphVector, []byte("changed HWEB-06 paragraphs\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	after, err = hasher.HashPackageWithRepositoryInputs(rustPackage, root, rustInputs)
	if err != nil {
		t.Fatal(err)
	}
	if before == after {
		t.Fatal("editing HWEB-06 paragraphs vectors.json did not change the Rust package hash")
	}

	// Build a single synthetic checkout root in t.TempDir() so every package
	// path shares the same drive and root as repoRoot on Windows CI (where the
	// real checkout is on D:\\ and %TEMP% is on C:\\), while keeping the Cargo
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
	rustKilnRoot := filepath.Join(kilnRoot, "code", "packages", "rust", "historical-web")
	if err := os.WriteFile(filepath.Join(rustKilnRoot, "Cargo.toml"), []byte("[package]\nname = \"historical-web\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	twigHostRoot := filepath.Join(kilnRoot, "code", "packages", "rust", "historical-web-twig")
	twigVMPackageRoot := filepath.Join(kilnRoot, "code", "packages", "rust", "twig-vm")
	if err := os.WriteFile(filepath.Join(twigHostRoot, "Cargo.toml"), []byte("[package]\nname = \"historical-web-twig\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dev-dependencies]\ntwig-vm = { path = \"../twig-vm\" }\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(filepath.Join(twigVMPackageRoot, "Cargo.toml"), []byte("[package]\nname = \"twig-vm\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	graph, err := buildKilnLegacyGraph(packages, kilnRoot)
	if err != nil {
		t.Fatalf("build Kiln graph: %v", err)
	}
	foundPython, foundRust, foundTwigHost := false, false, false
	for _, node := range graph.Packages {
		switch node.Name {
		case "python/historical-web":
			if !reflect.DeepEqual(node.RepoInputs, wantKilnInputs) || len(node.RepoInputGlobs) != 0 || node.RepoInputsUnknown {
				t.Fatalf("Python Kiln inputs = %v, globs = %v, unknown = %v; want %v", node.RepoInputs, node.RepoInputGlobs, node.RepoInputsUnknown, wantKilnInputs)
			}
			foundPython = true
		case "rust/historical-web":
			want := []string{historicalWebHTML2ParagraphsPath, historicalWebVectorsPath}
			if !reflect.DeepEqual(node.RepoInputs, want) || len(node.RepoInputGlobs) != 0 || node.RepoInputsUnknown {
				t.Fatalf("Rust Kiln inputs = %v, globs = %v, unknown = %v; want %v", node.RepoInputs, node.RepoInputGlobs, node.RepoInputsUnknown, want)
			}
			foundRust = true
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
	if !foundPython || !foundRust || !foundTwigHost {
		t.Fatalf("Kiln graph missing consumers: Python=%v Rust=%v Twig host=%v", foundPython, foundRust, foundTwigHost)
	}
}
