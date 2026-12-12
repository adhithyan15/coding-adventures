package main

import (
	"go/ast"
	"go/parser"
	"go/token"
	"go/types"
	"runtime"
	"testing"
)

func TestA1OwnerPathUsesHostFilesystemSemantics(t *testing.T) {
	if got := cleanOwnerPath(""); got != "" {
		t.Fatalf("empty source key cleaned to %q", got)
	}
	if got, want := cleanOwnerPath("a/./b.go"), cleanOwnerPath("a/b.go"); got != want {
		t.Fatalf("dot alias key = %q, want canonical %q", got, want)
	}
	literalBackslash := cleanOwnerPath("a\\b.go")
	if runtime.GOOS != "windows" && literalBackslash == cleanOwnerPath("a/b.go") {
		t.Fatalf("Unix literal backslash collapsed into a path separator: %q", literalBackslash)
	}
}

func TestA1TypedContextIndexUsesTheSameCanonicalPathKey(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("a backslash is a host path separator on Windows")
	}
	const literalKey = "a\\b.go"
	const slashKey = "a/b.go"
	fset := token.NewFileSet()
	literalFile, err := parser.ParseFile(fset, literalKey, "package fixture\n", 0)
	if err != nil {
		t.Fatal(err)
	}
	slashFile, err := parser.ParseFile(fset, slashKey, "package fixture\n", 0)
	if err != nil {
		t.Fatal(err)
	}
	literalInfo, slashInfo := &types.Info{}, &types.Info{}
	files := map[string]*ast.File{literalKey: literalFile, slashKey: slashFile}
	infos := map[string]*types.Info{literalKey: literalInfo, slashKey: slashInfo}
	scope := &sourceScope{
		name: "tests", fset: fset, files: files,
		typedContexts: []netTypedContext{
			{name: "literal-context", files: map[string]*ast.File{literalKey: literalFile}, infos: map[string]*types.Info{literalKey: literalInfo}},
			{name: "slash-context", files: map[string]*ast.File{slashKey: slashFile}, infos: map[string]*types.Info{slashKey: slashInfo}},
		},
	}
	got := helperTypedContextsByFile(scope, infos)
	if got[cleanOwnerPath(literalKey)] != "literal-context" || got[cleanOwnerPath(slashKey)] != "slash-context" {
		t.Fatalf("canonical context lookup conflated source keys: %#v", got)
	}
}

func TestOrdinarySourceEventDedupeIgnoresA1ProofAlternatives(t *testing.T) {
	source := sourcePosition{path: "same.go", offset: 37, namespace: sourceNamespaceRelative}
	first := DetectedCapability{
		source: source, File: "same.go", Line: 2, Capability: "net:*:*", Evidence: "network handle escapes",
		orderToken: []findingOriginKey{
			{present: true, scope: "production", file: "same.go", offset: 10, role: "argument", parameterOrdinal: 0},
			{present: true, scope: "production", file: "same.go", offset: 20, role: "argument", parameterOrdinal: 1},
		},
	}
	alternateProof := first
	alternateProof.orderToken = []findingOriginKey{first.orderToken[1]}
	for _, input := range [][]DetectedCapability{{first, alternateProof}, {alternateProof, first}} {
		got := dedupeDetections(input)
		if len(got) != 1 {
			t.Fatalf("ordinary duplicate event split by ancillary helper proof metadata: %#v", got)
		}
		if got[0].source != source || got[0].Capability != first.Capability || got[0].Evidence != first.Evidence {
			t.Fatalf("ordinary duplicate event changed physical or semantic identity: %#v", got[0])
		}
	}
}

func TestFlattenScopedResultKeepsSameDisplayPathInEachOwnerScope(t *testing.T) {
	source := sourcePosition{path: "same.go", offset: 37, namespace: sourceNamespaceRelative}
	production := DetectedCapability{
		source: source, File: "same.go", Line: 2, Capability: "net:*:*", Evidence: "network handle escapes",
		orderToken: []findingOriginKey{{present: true, scope: "production", file: "same.go", offset: 10, role: "argument", parameterOrdinal: 0}},
	}
	tests := DetectedCapability{
		source: source, File: "same.go", Line: 2, Capability: "net:*:*", Evidence: "network handle escapes",
		orderToken: []findingOriginKey{{present: true, scope: "tests", file: "same.go", offset: 20, role: "argument", parameterOrdinal: 0}},
	}
	got := flattenScopedResult(&ScopedAnalysisResult{
		Production: AnalysisResult{Detected: []DetectedCapability{production}},
		Tests:      AnalysisResult{Detected: []DetectedCapability{tests}},
	})
	if len(got.Detected) != 2 || got.Detected[0].orderToken[0].scope != "production" || got.Detected[1].orderToken[0].scope != "tests" {
		t.Fatalf("flattening merged or reordered owner scopes with the same display path: %#v", got.Detected)
	}
}
