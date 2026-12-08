package main

import (
	"go/ast"
	"go/parser"
	"go/token"
	"strings"
	"testing"
)

func TestCompareOriginKeysPrioritizesAcquisitionTuple(t *testing.T) {
	left := []findingOriginKey{{present: true, scope: "production", file: "a.go", offset: 10, kind: "connection", action: "connect", target: "z:9", resultOrdinal: 0, helperScope: "z-scope", parameterOrdinal: 4}}
	right := []findingOriginKey{{present: true, scope: "production", file: "a.go", offset: 10, kind: "connection", action: "listen", target: "a:1", resultOrdinal: 0, helperScope: "a-scope", parameterOrdinal: 0}}
	if got := compareOriginKeys(left, right); got >= 0 {
		t.Fatalf("acquisition action must order before ancillary helper identity: %d", got)
	}
	if got := compareOriginKeys(nil, left); got >= 0 {
		t.Fatalf("empty origin tuple must sort before present tuple: %d", got)
	}
}

func TestAnalyzeSourceScopeOrdersDistinctSameLineEventsAcrossCodes(t *testing.T) {
	source := "package fixture\nimport (\"os\"; \"unsafe\")\nfunc f(){ _, _ = os.ReadFile(\"a\"), os.ReadFile(\"b\"); _ = unsafe.Pointer(nil) }\n"
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, "z.go", source, parser.ParseComments)
	if err != nil {
		t.Fatal(err)
	}
	scope := &sourceScope{
		files:           map[string]*ast.File{"z.go": file},
		fset:            fset,
		manifestData:    []byte(`{"version":1,"package":"go/fixture","capabilities":[],"justification":"test"}`),
		manifestPresent: true,
	}
	result := analyzeSourceScope(".", "go/fixture", "production", scope, nil, nil, nil, false)
	if got, want := len(result.Detected), 2; got != want {
		t.Fatalf("detection count = %d, want %d: %+v", got, want, result.Detected)
	}
	if got, want := len(result.Violations), 3; got != want {
		t.Fatalf("violation count = %d, want %d: %+v", got, want, result.Violations)
	}
	wantCodes := []string{"CAP001", "CAP001", "CAP002"}
	for i, want := range wantCodes {
		if result.Violations[i].Code != want {
			t.Fatalf("violation[%d].Code = %s, want %s: %+v", i, result.Violations[i].Code, want, result.Violations)
		}
	}
	if !strings.Contains(result.Violations[0].Message, `os.ReadFile call`) || !strings.Contains(result.Violations[1].Message, `os.ReadFile call`) {
		t.Fatalf("same-line calls were not both retained in source order: %+v", result.Violations)
	}
	if result.Detected[0].source.offset >= result.Detected[1].source.offset {
		t.Fatalf("physical offsets are not strictly ordered: %+v", result.Detected)
	}
}

func TestRunPrintsCanonicalPathAndViolationOrder(t *testing.T) {
	dir := physicalTestDir(t)
	ensureTestModule(t, dir, "go/test-pkg")
	writeManifestInDir(t, dir, `{"version":1,"package":"go/test-pkg","capabilities":[],"justification":"ordering fixture"}`)
	// Create in reverse path order to make directory/map iteration observable.
	zSource := "package fixture\nimport (\"os\"; \"unsafe\")\n//line display.go:900\nfunc z(){ _, _ = os.ReadFile(\"a\"), os.ReadFile(\"b\"); _ = unsafe.Pointer(nil); _, _ = os.ReadFile(\"c\"), os.ReadFile(\"d\") }\n"
	aSource := "package fixture\nimport \"os\"\nfunc a(){ _, _ = os.ReadFile(\"c\"), os.ReadFile(\"d\") }\n"
	testSource := "package fixture\nimport \"os\"\nfunc testUse(){ _, _ = os.ReadFile(\"e\"), os.ReadFile(\"f\") }\n"
	writeGoFile(t, dir, "z.go", zSource)
	writeGoFile(t, dir, "a.go", aSource)
	writeGoFile(t, dir, "m_test.go", testSource)
	api, err := AnalyzeScopes(dir)
	if err != nil {
		t.Fatal(err)
	}
	wantProduction := []struct {
		file         string
		line, offset int
	}{
		{"a.go", 3, strings.Index(aSource, "os.ReadFile(\"c\")")},
		{"a.go", 3, strings.Index(aSource, "os.ReadFile(\"d\")")},
		{"z.go", 900, strings.Index(zSource, "os.ReadFile(\"a\")")},
		{"z.go", 900, strings.Index(zSource, "os.ReadFile(\"b\")")},
		{"z.go", 900, strings.Index(zSource, "os.ReadFile(\"c\")")},
		{"z.go", 900, strings.Index(zSource, "os.ReadFile(\"d\")")},
	}
	if len(api.Production.Detected) != len(wantProduction) {
		t.Fatalf("API production detections = %+v", api.Production.Detected)
	}
	for i, want := range wantProduction {
		got := api.Production.Detected[i]
		if got.File != want.file || got.Line != want.line || got.source.offset != want.offset {
			t.Fatalf("API production detection[%d]=(%s,%d,%d), want (%s,%d,%d)", i, got.File, got.Line, got.source.offset, want.file, want.line, want.offset)
		}
	}
	if len(api.Tests.Detected) != 2 || api.Tests.Detected[0].File != "m_test.go" || api.Tests.Detected[1].File != "m_test.go" {
		t.Fatalf("API test detections did not retain distinct uses: %+v", api.Tests.Detected)
	}
	var stdout, stderr strings.Builder
	if code := run(dir, false, &stdout, &stderr); code != 1 {
		t.Fatalf("run exit = %d, want 1; stderr=%q stdout=%q", code, stderr.String(), stdout.String())
	}
	if stderr.Len() != 0 {
		t.Fatalf("unexpected stderr: %q", stderr.String())
	}
	var verboseFirst, verboseSecond strings.Builder
	if code := run(dir, true, &verboseFirst, &stderr); code != 1 {
		t.Fatalf("verbose run exit = %d, want 1", code)
	}
	if code := run(dir, true, &verboseSecond, &stderr); code != 1 {
		t.Fatalf("second verbose run exit = %d, want 1", code)
	}
	if verboseFirst.String() != verboseSecond.String() {
		t.Fatalf("public verbose output changed across identical runs:\nfirst:\n%s\nsecond:\n%s", verboseFirst.String(), verboseSecond.String())
	}
	if got := strings.Count(verboseFirst.String(), "z.go:900: fs:read:* (os.ReadFile call)"); got != 4 {
		t.Fatalf("same-line detection multiplicity = %d, want 4; output=%q", got, verboseFirst.String())
	}
	want := []string{
		"production: a.go:3: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"production: a.go:3: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"production: z.go:900: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"production: z.go:900: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"production: z.go:900: [CAP002] banned construct: unsafe.Pointer conversion",
		"production: z.go:900: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"production: z.go:900: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"tests: m_test.go:3: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"tests: m_test.go:3: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
	}
	var got []string
	for _, line := range strings.Split(strings.TrimSuffix(stdout.String(), "\n"), "\n") {
		if strings.Contains(line, "[CAP001]") || strings.Contains(line, "[CAP002]") {
			got = append(got, line)
		}
	}
	if len(got) != len(want) {
		t.Fatalf("violation lines = %d, want %d: %q", len(got), len(want), got)
	}
	for i := range want {
		if got[i] != want[i] {
			t.Fatalf("violation[%d]=%q, want %q; all=%q", i, got[i], want[i], got)
		}
	}
}
