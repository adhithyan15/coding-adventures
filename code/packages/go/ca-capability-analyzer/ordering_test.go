package main

import (
	"bytes"
	"context"
	"encoding/json"
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"runtime"
	"sort"
	"strings"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/packages/go/ca-capability-analyzer/tools/typeexports"
)

type orderingLedgerEvent struct {
	scope      string
	path       string
	line       int
	offset     int
	capability CapabilityString
	evidence   string
}

type orderingLedgerViolation struct {
	scope string
	code  string
	path  string
	line  int
	text  string
}

type orderingLedgerBanned struct {
	scope     string
	path      string
	line      int
	offset    int
	construct string
	kind      string
}

const orderingProductionSource = "package fixture\nimport (\"os\"; \"unsafe\")\nfunc prod(){ var p int; _ = unsafe.Pointer(&p); _ = unsafe.Pointer(&p); _,_ = os.ReadFile(\"x\"); _,_ = os.ReadFile(\"y\") }\n"
const orderingNetworkSource = "package fixture\nimport \"net\"\nfunc netProd(){ _,_ = net.Dial(\"tcp\", \"example.com:80\") }\n"
const orderingTestSource = "package fixture\nimport (\"os\"; \"net\")\n//line virtual.go:900\nfunc TestEvents(){ _,_ = os.ReadFile(\"a\"); _,_ = os.ReadFile(\"b\"); _,_ = net.Listen(\"tcp\", \"127.0.0.1:0\") }\n"

func TestNormalizedSourcePathsKeepsSameBasenameFilesDistinct(t *testing.T) {
	root := filepath.Join(t.TempDir(), "package")
	left := filepath.Join(root, "a.go")
	right := filepath.Join(root, "nested", "a.go")
	paths := normalizedSourcePaths(map[string]*ast.File{left: {}, right: {}})
	if paths[left] != "a.go" || paths[right] != "nested/a.go" || strings.Contains(paths[left], root) || strings.Contains(paths[right], root) {
		t.Fatalf("absolute AST paths were not reduced to distinct package-relative keys: %#v", paths)
	}
}

func TestNormalizedSourcePathsEmptyRelativeAndMixedInputs(t *testing.T) {
	if got := normalizedSourcePaths(map[string]*ast.File{}); len(got) != 0 {
		t.Fatalf("empty input produced paths: %#v", got)
	}
	relative := filepath.Join("nested", "..", "src", "a.go")
	gotRelative := normalizedSourcePaths(map[string]*ast.File{relative: {}})
	if gotRelative[relative] != "src/a.go" {
		t.Fatalf("relative path was not cleaned and slash-normalized: %#v", gotRelative)
	}
	absolute, err := filepath.Abs(filepath.Join(t.TempDir(), "analyzer-package", "a.go"))
	if err != nil {
		t.Fatal(err)
	}
	mixedInput := map[string]*ast.File{absolute: {}, "relative.go": {}}
	gotMixed := normalizedSourcePaths(mixedInput)
	if gotMixed[absolute] != "a.go" || gotMixed["relative.go"] != "relative.go" {
		t.Fatalf("mixed absolute/relative input normalization mismatch: got %#v; want normalized a.go plus relative key", gotMixed)
	}
	permuted := map[string]*ast.File{"relative.go": {}, absolute: {}}
	if got := normalizedSourcePaths(permuted); !reflect.DeepEqual(got, gotMixed) {
		t.Fatalf("map insertion order changed normalization: first %#v, second %#v", gotMixed, got)
	}
}

func TestPhysicalSourcePositionInvalidPositionUsesZeroOffset(t *testing.T) {
	fset := token.NewFileSet()
	for name, pos := range map[string]token.Pos{"NoPos": token.NoPos, "outside FileSet": token.Pos(1 << 20)} {
		got := physicalSourcePosition(filepath.Join("nested", "..", "pkg", "a.go"), fset, pos)
		if got.path != "pkg/a.go" || got.offset != 0 {
			t.Errorf("%s: got %#v, want pkg/a.go at offset 0", name, got)
		}
	}
}

func TestDetectCapabilitiesASTPathIdentityIsInjectiveAndDeterministic(t *testing.T) {
	absolute, err := filepath.Abs(filepath.Join(t.TempDir(), "p", "a.go"))
	if err != nil {
		t.Fatal(err)
	}
	const source = "package fixture\nimport \"os\"\nfunc f(){ _,_ = os.ReadFile(\"x\") }\n"
	keyOrders := [][]string{
		{absolute, "@absolute/a.go", "a.go", "./a.go"},
		{"./a.go", "a.go", "@absolute/a.go", absolute},
		{"a.go", absolute, "./a.go", "@absolute/a.go"},
	}
	type row struct {
		file, path string
		offset     int
		capability CapabilityString
		evidence   string
	}
	want := []row{
		{"@absolute/a.go", "@absolute/a.go", 44, "fs:read:*", "os.ReadFile call"},
		{"./a.go", "a.go", 44, "fs:read:*", "os.ReadFile call"},
		{"a.go", "a.go", 44, "fs:read:*", "os.ReadFile call"},
		{absolute, "a.go", 44, "fs:read:*", "os.ReadFile call"},
	}
	for attempt, keys := range keyOrders {
		fset := token.NewFileSet()
		files := make(map[string]*ast.File, len(keys))
		for _, key := range keys {
			parsed, err := parser.ParseFile(fset, key, source, 0)
			if err != nil {
				t.Fatal(err)
			}
			files[key] = parsed
		}
		got := DetectCapabilities(fset, files)
		rows := make([]row, 0, len(got))
		for _, item := range got {
			rows = append(rows, row{item.File, item.source.path, item.source.offset, item.Capability, item.Evidence})
		}
		if !reflect.DeepEqual(rows, want) {
			t.Fatalf("key-order permutation %d changed source identity/order or lost an event: got %#v, want %#v", attempt, rows, want)
		}
		if distinct := dedupeDetections(got); len(distinct) != 4 {
			t.Fatalf("key-order permutation %d deduped distinct cleaned-path identities: got %d events (%#v)", attempt, len(distinct), distinct)
		}
		duplicate := dedupeDetections([]DetectedCapability{got[0], got[0]})
		if len(duplicate) != 1 {
			t.Fatalf("exact same source/event identity was not deduped once: %#v", duplicate)
		}
	}
}

func TestOrderingComparatorsUseSemanticTiesAcrossPermutations(t *testing.T) {
	loc := sourcePosition{path: "a.go", offset: 7}
	locLater := sourcePosition{path: "a.go", offset: 9}
	other := sourcePosition{path: "b.go", offset: 1}
	bannedRows := []BannedConstruct{
		{source: loc, File: "a.go", Line: 2, Construct: bannedConstructUnsafePointer, Kind: "unsafe.Pointer conversion"},
		{source: loc, File: "a.go", Line: 2, Construct: bannedConstructImportC, Kind: `import "C" (CGo)`},
		{source: loc, File: "a.go", Line: 2, Construct: bannedConstructUnsafePointer, Kind: "unsafe.Pointer"},
	}
	wantBanned := []BannedConstruct{
		{source: loc, File: "a.go", Line: 2, Construct: bannedConstructImportC, Kind: `import "C" (CGo)`},
		{source: loc, File: "a.go", Line: 2, Construct: bannedConstructUnsafePointer, Kind: "unsafe.Pointer"},
		{source: loc, File: "a.go", Line: 2, Construct: bannedConstructUnsafePointer, Kind: "unsafe.Pointer conversion"},
	}
	bannedInputs := [][]BannedConstruct{
		bannedRows,
		{bannedRows[2], bannedRows[0], bannedRows[1]},
		{bannedRows[1], bannedRows[2], bannedRows[0]},
	}
	for i, input := range bannedInputs {
		got := append([]BannedConstruct(nil), input...)
		sortBannedConstructs(got)
		if !reflect.DeepEqual(got, wantBanned) {
			t.Errorf("banned permutation %d: got %#v, want %#v", i, got, wantBanned)
		}
	}

	detectedRows := []DetectedCapability{
		{source: loc, File: "a.go", Line: 2, Capability: "net:read:*", Evidence: "b evidence"},
		{source: loc, File: "a.go", Line: 2, Capability: "fs:read:*", Evidence: "z evidence"},
		{source: loc, File: "a.go", Line: 2, Capability: "fs:read:*", Evidence: "a evidence"},
		{source: locLater, File: "a.go", Line: 3, Capability: "fs:read:*", Evidence: "a evidence"},
	}
	wantDetected := []DetectedCapability{
		{source: loc, File: "a.go", Line: 2, Capability: "fs:read:*", Evidence: "a evidence"},
		{source: loc, File: "a.go", Line: 2, Capability: "fs:read:*", Evidence: "z evidence"},
		{source: loc, File: "a.go", Line: 2, Capability: "net:read:*", Evidence: "b evidence"},
		{source: locLater, File: "a.go", Line: 3, Capability: "fs:read:*", Evidence: "a evidence"},
	}
	detectedInputs := [][]DetectedCapability{
		detectedRows,
		{detectedRows[3], detectedRows[1], detectedRows[0], detectedRows[2]},
		{detectedRows[2], detectedRows[0], detectedRows[3], detectedRows[1]},
	}
	violations := []Violation{
		{source: other, Code: "CAP002", sortPrimary: bannedConstructUnsafePointer, sortSecondary: "unsafe.Pointer conversion", Message: "b.go:1 CAP002 literal"},
		{source: loc, Code: "CAP002", sortPrimary: bannedConstructUnsafePointer, sortSecondary: "unsafe.Pointer conversion", Message: "a.go:2 CAP002 Z"},
		{source: loc, Code: "CAP001", sortPrimary: "net:read:*", sortSecondary: "b evidence", Message: "a.go:2 CAP001 net"},
		{source: loc, Code: "CAP001", sortPrimary: "fs:read:*", sortSecondary: "z evidence", Message: "a.go:2 CAP001 A"},
		{source: loc, Code: "CAP001", sortPrimary: "fs:read:*", sortSecondary: "a evidence", Message: "a.go:2 CAP001 Z"},
		{source: loc, Code: "CAP002", sortPrimary: bannedConstructImportC, sortSecondary: `import "C" (CGo)`, Message: "a.go:2 CAP002 cgo"},
		{source: loc, Code: "CAP002", sortPrimary: bannedConstructUnsafePointer, sortSecondary: "unsafe.Pointer", Message: "a.go:2 CAP002 A"},
		{source: locLater, Code: "CAP002", sortPrimary: bannedConstructImportC, sortSecondary: `import "C" (CGo)`, Message: "a.go:3 CAP002 later"},
	}
	wantViolations := []Violation{
		{source: loc, Code: "CAP001", sortPrimary: "fs:read:*", sortSecondary: "a evidence", Message: "a.go:2 CAP001 Z"},
		{source: loc, Code: "CAP001", sortPrimary: "fs:read:*", sortSecondary: "z evidence", Message: "a.go:2 CAP001 A"},
		{source: loc, Code: "CAP001", sortPrimary: "net:read:*", sortSecondary: "b evidence", Message: "a.go:2 CAP001 net"},
		{source: loc, Code: "CAP002", sortPrimary: bannedConstructImportC, sortSecondary: `import "C" (CGo)`, Message: "a.go:2 CAP002 cgo"},
		{source: loc, Code: "CAP002", sortPrimary: bannedConstructUnsafePointer, sortSecondary: "unsafe.Pointer", Message: "a.go:2 CAP002 A"},
		{source: loc, Code: "CAP002", sortPrimary: bannedConstructUnsafePointer, sortSecondary: "unsafe.Pointer conversion", Message: "a.go:2 CAP002 Z"},
		{source: locLater, Code: "CAP002", sortPrimary: bannedConstructImportC, sortSecondary: `import "C" (CGo)`, Message: "a.go:3 CAP002 later"},
		{source: other, Code: "CAP002", sortPrimary: bannedConstructUnsafePointer, sortSecondary: "unsafe.Pointer conversion", Message: "b.go:1 CAP002 literal"},
	}
	inputs := [][]Violation{
		violations,
		{violations[7], violations[3], violations[0], violations[6], violations[2], violations[5], violations[4], violations[1]},
		{violations[1], violations[4], violations[2], violations[0], violations[7], violations[5], violations[6], violations[3]},
	}
	for i, input := range inputs {
		got := AnalysisResult{
			Detected:   append([]DetectedCapability(nil), detectedInputs[i]...),
			Banned:     append([]BannedConstruct(nil), bannedInputs[i]...),
			Violations: append([]Violation(nil), input...),
		}
		sortAnalysisFindings(&got)
		if !reflect.DeepEqual(got.Detected, wantDetected) {
			t.Errorf("detected permutation %d: got %#v, want %#v", i, got.Detected, wantDetected)
		}
		if !reflect.DeepEqual(got.Banned, wantBanned) {
			t.Errorf("integrated banned permutation %d: got %#v, want %#v", i, got.Banned, wantBanned)
		}
		if !reflect.DeepEqual(got.Violations, wantViolations) {
			t.Errorf("violation permutation %d: got %#v, want %#v", i, got.Violations, wantViolations)
		}
	}
}

// TestOrdinaryFindingOrderEndToEnd checks a source-derived fixed ledger across
// both scope APIs and the public compiled CLI. The ledger below is deliberately
// literal: offsets do not come from the analyzer's AST metadata.
func TestOrdinaryFindingOrderEndToEnd(t *testing.T) {
	root := physicalTestDir(t)
	module := "example.com/code/packages/go/order-fixture"
	writeFixture(t, root, "go.mod", "module "+module+"\n\ngo 1.23\n")
	writeFixture(t, root, "a_events.go", orderingProductionSource)
	writeFixture(t, root, "z_net.go", orderingNetworkSource)
	writeFixture(t, root, "events_test.go", orderingTestSource)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/order-fixture","capabilities":[{"category":"net","action":"connect","target":"*:*","justification":"Exercise the declared production network capability."}],"justification":"Exercise deterministic ordinary finding order."}`)
	writeFixture(t, root, testManifestName, `{"version":1,"package":"go/order-fixture","capabilities":[{"category":"net","action":"listen","target":"127.0.0.1:0","justification":"Exercise the declared test network capability."}],"justification":"Exercise deterministic test finding order."}`)

	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatalf("prepare local offline standard-library exports: %v", err)
	}
	scopes, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatal(err)
	}

	var gotBanned []orderingLedgerBanned
	for _, scoped := range []struct {
		name   string
		result AnalysisResult
	}{{"production", scopes.Production}, {"tests", scopes.Tests}} {
		for _, item := range scoped.result.Banned {
			gotBanned = append(gotBanned, orderingLedgerBanned{scoped.name, item.source.path, item.Line, item.source.offset, item.Construct, item.Kind})
		}
	}
	wantBanned := []orderingLedgerBanned{
		{"production", "a_events.go", 3, 68, bannedConstructUnsafePointer, "unsafe.Pointer conversion"},
		{"production", "a_events.go", 3, 92, bannedConstructUnsafePointer, "unsafe.Pointer conversion"},
	}
	if !reflect.DeepEqual(gotBanned, wantBanned) {
		t.Fatalf("banned physical event ledger mismatch: got %#v, want %#v", gotBanned, wantBanned)
	}

	wantEvents := []orderingLedgerEvent{
		{scope: "production", path: "a_events.go", line: 3, offset: 118, capability: "fs:read:*", evidence: "os.ReadFile call"},
		{scope: "production", path: "a_events.go", line: 3, offset: 142, capability: "fs:read:*", evidence: "os.ReadFile call"},
		{scope: "production", path: "z_net.go", line: 3, offset: 51, capability: "net:connect:example.com:80", evidence: "net.Dial connect call"},
		{scope: "tests", path: "events_test.go", line: 900, offset: 84, capability: "fs:read:*", evidence: "os.ReadFile call"},
		{scope: "tests", path: "events_test.go", line: 900, offset: 108, capability: "fs:read:*", evidence: "os.ReadFile call"},
		{scope: "tests", path: "events_test.go", line: 900, offset: 132, capability: "net:listen:127.0.0.1:0", evidence: "net.Listen listen call"},
	}
	wantViolations := []orderingLedgerViolation{
		{scope: "production", code: "CAP002", path: "a_events.go", line: 3, text: "a_events.go:3: [CAP002] banned construct: unsafe.Pointer conversion"},
		{scope: "production", code: "CAP002", path: "a_events.go", line: 3, text: "a_events.go:3: [CAP002] banned construct: unsafe.Pointer conversion"},
		{scope: "production", code: "CAP001", path: "a_events.go", line: 3, text: "a_events.go:3: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go"},
		{scope: "production", code: "CAP001", path: "a_events.go", line: 3, text: "a_events.go:3: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go"},
		{scope: "tests", code: "CAP001", path: "events_test.go", line: 900, text: "events_test.go:900: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go"},
		{scope: "tests", code: "CAP001", path: "events_test.go", line: 900, text: "events_test.go:900: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go"},
	}
	assertOrderingLedger(t, scopes, wantEvents, wantViolations)

	// The flattened compatibility API must preserve production then test scope
	// order and the same per-scope physical ordering (without offline exports it
	// intentionally retains the established coarse network classification).
	flat, flatErr := AnalyzeDir(root)
	if flatErr != nil {
		t.Fatalf("AnalyzeDir returned an unexpected analysis error: %v", flatErr)
	}
	gotFlatBanned := make([]orderingLedgerBanned, 0, len(flat.Banned))
	for _, item := range flat.Banned {
		gotFlatBanned = append(gotFlatBanned, orderingLedgerBanned{"flattened", item.source.path, item.Line, item.source.offset, item.Construct, item.Kind})
	}
	wantFlatBanned := []orderingLedgerBanned{
		{"flattened", "a_events.go", 3, 68, bannedConstructUnsafePointer, "unsafe.Pointer conversion"},
		{"flattened", "a_events.go", 3, 92, bannedConstructUnsafePointer, "unsafe.Pointer conversion"},
	}
	if !reflect.DeepEqual(gotFlatBanned, wantFlatBanned) {
		t.Fatalf("AnalyzeDir flattened banned ledger mismatch: got %#v, want %#v", gotFlatBanned, wantFlatBanned)
	}
	gotFlatEvents := make([]orderingLedgerEvent, 0, len(flat.Detected))
	for _, item := range flat.Detected {
		gotFlatEvents = append(gotFlatEvents, orderingLedgerEvent{path: item.source.path, line: item.Line, offset: item.source.offset, capability: item.Capability, evidence: item.Evidence})
	}
	wantFlatEvents := []orderingLedgerEvent{
		{path: "a_events.go", line: 3, offset: 118, capability: "fs:read:*", evidence: "os.ReadFile call"},
		{path: "a_events.go", line: 3, offset: 142, capability: "fs:read:*", evidence: "os.ReadFile call"},
		{path: "z_net.go", line: 2, offset: 23, capability: "net:*:*", evidence: "unresolved net operation requires offline type exports"},
		{path: "events_test.go", line: 2, offset: 30, capability: "net:*:*", evidence: "unresolved net operation requires offline type exports"},
		{path: "events_test.go", line: 900, offset: 84, capability: "fs:read:*", evidence: "os.ReadFile call"},
		{path: "events_test.go", line: 900, offset: 108, capability: "fs:read:*", evidence: "os.ReadFile call"},
	}
	if !reflect.DeepEqual(gotFlatEvents, wantFlatEvents) {
		t.Fatalf("AnalyzeDir flattened event order mismatch:\n got: %#v\nwant: %#v", gotFlatEvents, wantFlatEvents)
	}
	gotFlatViolations := make([]string, 0, len(flat.Violations))
	for _, item := range flat.Violations {
		gotFlatViolations = append(gotFlatViolations, item.Code+"\x00"+item.Message)
	}
	wantFlatViolations := []string{
		"CAP002\x00a_events.go:3: [CAP002] banned construct: unsafe.Pointer conversion",
		"CAP002\x00a_events.go:3: [CAP002] banned construct: unsafe.Pointer conversion",
		"CAP001\x00a_events.go:3: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"CAP001\x00a_events.go:3: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"CAP001\x00z_net.go:2: [CAP001] undeclared capability: net:*:* (unresolved net operation requires offline type exports) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"CAP001\x00events_test.go:2: [CAP001] undeclared capability: net:*:* (unresolved net operation requires offline type exports) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"CAP001\x00events_test.go:900: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"CAP001\x00events_test.go:900: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
	}
	if !reflect.DeepEqual(gotFlatViolations, wantFlatViolations) {
		t.Fatalf("AnalyzeDir flattened violation order mismatch:\n got: %#v\nwant: %#v", gotFlatViolations, wantFlatViolations)
	}

	// A wrong-sort control reverses the ordered event and violation slices while
	// preserving their full multiset and exit classification. Exact-order checks
	// must reject it; the legacy line-key collapse control must reject the loss
	// of one same-line event.
	all := append(append([]DetectedCapability(nil), scopes.Production.Detected...), scopes.Tests.Detected...)
	wrongSort := append([]DetectedCapability(nil), all...)
	sort.SliceStable(wrongSort, func(i, j int) bool {
		return sourcePositionLess(wrongSort[j].source, wrongSort[i].source)
	})
	if !sameDetectionMultiset(all, wrongSort) || reflect.DeepEqual(all, wrongSort) {
		t.Fatalf("wrong-sort control did not preserve the multiset while changing order")
	}
	allViolations := append(append([]Violation(nil), scopes.Production.Violations...), scopes.Tests.Violations...)
	wrongViolations := append([]Violation(nil), allViolations...)
	for left, right := 0, len(wrongViolations)-1; left < right; left, right = left+1, right-1 {
		wrongViolations[left], wrongViolations[right] = wrongViolations[right], wrongViolations[left]
	}
	if !sameViolationMultiset(allViolations, wrongViolations) || reflect.DeepEqual(allViolations, wrongViolations) || scopes.Passed() {
		t.Fatalf("wrong-sort control did not preserve violations and failure classification")
	}
	collapsed := legacyLineKeyCollapse(scopes.Tests.Detected)
	if len(collapsed) == len(scopes.Tests.Detected) || len(scopes.Tests.Detected) != 3 {
		t.Fatalf("legacy collapse control did not demonstrate the same-line multiplicity loss: got %d from %d", len(collapsed), len(scopes.Tests.Detected))
	}

	// Exercise the actual public CLI binary in three independent processes.
	binaryName := "ca-capability-analyzer"
	if runtime.GOOS == "windows" {
		binaryName += ".exe"
	}
	binary := filepath.Join(privateTestDir(t), binaryName)
	packageDir := filepath.Dir(mustSourceFilename(t))
	buildContext, cancel := context.WithTimeout(context.Background(), 2*time.Minute)
	defer cancel()
	build := exec.CommandContext(buildContext, hostGoTool(), "build", "-o", binary, ".")
	build.Dir = packageDir
	build.Env = append(os.Environ(), "GOTOOLCHAIN=local", "GOWORK=off", "GOFLAGS=")
	if output, err := build.CombinedOutput(); err != nil {
		t.Fatalf("build public CLI: %v\n%s", err, output)
	}
	wantStdout := "Detected capabilities (production scope):\n" +
		"  a_events.go:3: fs:read:* (os.ReadFile call)\n" +
		"  a_events.go:3: fs:read:* (os.ReadFile call)\n" +
		"  z_net.go:3: net:connect:example.com:80 (net.Dial connect call)\n" +
		"Banned constructs (production scope):\n" +
		"  a_events.go:3: unsafe.Pointer conversion\n" +
		"  a_events.go:3: unsafe.Pointer conversion\n" +
		"production: a_events.go:3: [CAP002] banned construct: unsafe.Pointer conversion\n" +
		"production: a_events.go:3: [CAP002] banned construct: unsafe.Pointer conversion\n" +
		"production: a_events.go:3: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go\n" +
		"production: a_events.go:3: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go\n" +
		"Detected capabilities (tests scope):\n" +
		"  events_test.go:900: fs:read:* (os.ReadFile call)\n" +
		"  events_test.go:900: fs:read:* (os.ReadFile call)\n" +
		"  events_test.go:900: net:listen:127.0.0.1:0 (net.Listen listen call)\n" +
		"tests: events_test.go:900: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go\n" +
		"tests: events_test.go:900: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go\n"
	for attempt := 0; attempt < 3; attempt++ {
		code, stdout, stderr := runOrderingCLI(t, binary, root, bundle)
		if code != 1 || stdout != wantStdout || stderr != "" {
			t.Fatalf("CLI run %d mismatch: exit=%d\nstdout=%q\nstderr=%q", attempt+1, code, stdout, stderr)
		}
	}

	// The wrong-sort source mutant is built and run through the same public CLI.
	// It must preserve every output line and the exit classification while
	// failing the exact ordered oracle.
	wrongOrderSource := readTestFile(t, filepath.Join(packageDir, "ordering.go"))
	wrongOrderSource = strings.Replace(wrongOrderSource, "return left.offset < right.offset", "return left.offset > right.offset", 1)
	if wrongOrderSource == readTestFile(t, filepath.Join(packageDir, "ordering.go")) {
		t.Fatal("wrong-sort mutation anchor was not found")
	}
	wrongOrderBinary := filepath.Join(privateTestDir(t), binaryName)
	buildCLIOverlay(t, packageDir, wrongOrderBinary, filepath.Join(privateTestDir(t), "wrong-order-overlay"), "ordering.go", wrongOrderSource)
	wrongCode, wrongOutput, wrongErr := runOrderingCLI(t, wrongOrderBinary, root, bundle)
	if wrongCode != 1 || wrongErr != "" || wrongOutput == wantStdout || !sameOutputLineMultiset(wrongOutput, wantStdout) {
		t.Fatalf("wrong-sort CLI control did not preserve multiset/classification and fail exact order: exit=%d\n%s", wrongCode, wrongOutput)
	}

	// The legacy line-key collapse mutant runs at the public boundary too. Its
	// output remains a violation (exit 1) but loses one same-line read in each
	// scope, proving the multiplicity oracle detects the old behavior.
	collapseSource := readTestFile(t, filepath.Join(packageDir, "scopes.go"))
	oldKey := "key := eventKey{source: item.source, capability: item.Capability, evidence: item.Evidence}"
	newKey := "key := eventKey{source: sourcePosition{path: item.File, offset: item.Line}, capability: item.Capability, evidence: item.Evidence}"
	collapseSource = strings.Replace(collapseSource, oldKey, newKey, 1)
	if !strings.Contains(collapseSource, newKey) {
		t.Fatal("line-collapse mutation anchor was not found")
	}
	collapseBinary := filepath.Join(privateTestDir(t), binaryName)
	buildCLIOverlay(t, packageDir, collapseBinary, filepath.Join(privateTestDir(t), "collapse-overlay"), "scopes.go", collapseSource)
	collapseCode, collapseOutput, collapseErr := runOrderingCLI(t, collapseBinary, root, bundle)
	wantCollapsedOutput := wantStdout
	for _, duplicateLine := range []string{
		"  a_events.go:3: fs:read:* (os.ReadFile call)",
		"production: a_events.go:3: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
		"  events_test.go:900: fs:read:* (os.ReadFile call)",
		"tests: events_test.go:900: [CAP001] undeclared capability: fs:read:* (os.ReadFile call) — add to required_capabilities.json and regenerate gen_capabilities.go",
	} {
		var ok bool
		wantCollapsedOutput, ok = removeFirstOutputLine(wantCollapsedOutput, duplicateLine)
		if !ok {
			t.Fatalf("literal baseline lacks expected duplicate line %q", duplicateLine)
		}
	}
	if collapseCode != 1 || collapseErr != "" || collapseOutput != wantCollapsedOutput {
		t.Fatalf("line-collapse CLI control differs from the literal expected omission: exit=%d\ngot:\n%s\nwant:\n%s", collapseCode, collapseOutput, wantCollapsedOutput)
	}
}

func buildCLIOverlay(t *testing.T, packageDir, binary, overlayDir, changedName, replacement string) {
	t.Helper()
	if err := os.MkdirAll(overlayDir, 0o700); err != nil {
		t.Fatal(err)
	}
	replacementPath := filepath.Join(overlayDir, "replacement.go")
	if err := os.WriteFile(replacementPath, []byte(replacement), 0o600); err != nil {
		t.Fatal(err)
	}
	target, err := filepath.Abs(filepath.Join(packageDir, changedName))
	if err != nil {
		t.Fatal(err)
	}
	overlayPath := filepath.Join(overlayDir, "overlay.json")
	data, err := json.Marshal(struct {
		Replace map[string]string `json:"Replace"`
	}{Replace: map[string]string{target: replacementPath}})
	if err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(overlayPath, data, 0o600); err != nil {
		t.Fatal(err)
	}
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Minute)
	defer cancel()
	cmd := exec.CommandContext(ctx, hostGoTool(), "build", "-overlay", overlayPath, "-o", binary, ".")
	cmd.Dir = packageDir
	cmd.Env = append(os.Environ(), "GOTOOLCHAIN=local", "GOWORK=off", "GOFLAGS=")
	if output, err := cmd.CombinedOutput(); err != nil {
		t.Fatalf("build CLI source mutant %s: %v\n%s", changedName, err, output)
	}
}

func runOrderingCLI(t *testing.T, binary, root, bundle string) (int, string, string) {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	cmd := exec.CommandContext(ctx, binary, "--dir", root, "--type-exports", bundle, "--verbose")
	var stdout, stderr bytes.Buffer
	cmd.Stdout, cmd.Stderr = &stdout, &stderr
	err := cmd.Run()
	return exitCode(err), stdout.String(), stderr.String()
}

func readTestFile(t *testing.T, path string) string {
	t.Helper()
	data, err := os.ReadFile(path)
	if err != nil {
		t.Fatal(err)
	}
	return string(data)
}

func removeFirstOutputLine(output, wanted string) (string, bool) {
	lines := strings.Split(output, "\n")
	for index, line := range lines {
		if line == wanted {
			lines = append(lines[:index], lines[index+1:]...)
			return strings.Join(lines, "\n"), true
		}
	}
	return output, false
}

func sameOutputLineMultiset(left, right string) bool {
	counts := func(output string) map[string]int {
		result := map[string]int{}
		for _, line := range strings.Split(strings.TrimSuffix(output, "\n"), "\n") {
			result[line]++
		}
		return result
	}
	return reflect.DeepEqual(counts(left), counts(right))
}

func assertOrderingLedger(t *testing.T, scopes *ScopedAnalysisResult, events []orderingLedgerEvent, violations []orderingLedgerViolation) {
	t.Helper()
	var gotEvents []orderingLedgerEvent
	for _, scoped := range []struct {
		name   string
		result AnalysisResult
	}{{"production", scopes.Production}, {"tests", scopes.Tests}} {
		for _, item := range scoped.result.Detected {
			gotEvents = append(gotEvents, orderingLedgerEvent{scoped.name, item.source.path, item.Line, item.source.offset, item.Capability, item.Evidence})
		}
	}
	if !reflect.DeepEqual(gotEvents, events) {
		t.Fatalf("ordinary physical event ledger mismatch:\n got: %#v\nwant: %#v", gotEvents, events)
	}
	var gotViolations []orderingLedgerViolation
	for _, scoped := range []struct {
		name   string
		result AnalysisResult
	}{{"production", scopes.Production}, {"tests", scopes.Tests}} {
		for _, item := range scoped.result.Violations {
			var path string
			var line int
			if fields := strings.SplitN(item.Message, ":", 3); len(fields) == 3 {
				path = fields[0]
				fmt.Sscanf(fields[1], "%d", &line)
			}
			gotViolations = append(gotViolations, orderingLedgerViolation{scoped.name, item.Code, path, line, item.Message})
		}
	}
	if !reflect.DeepEqual(gotViolations, violations) {
		t.Fatalf("ordinary violation ledger mismatch:\n got: %#v\nwant: %#v", gotViolations, violations)
	}
}

func sameDetectionMultiset(left, right []DetectedCapability) bool {
	if len(left) != len(right) {
		return false
	}
	matched := make([]bool, len(right))
	for _, item := range left {
		found := false
		for index, candidate := range right {
			if !matched[index] && reflect.DeepEqual(item, candidate) {
				matched[index] = true
				found = true
				break
			}
		}
		if !found {
			return false
		}
	}
	return true
}

func sameViolationMultiset(left, right []Violation) bool {
	if len(left) != len(right) {
		return false
	}
	matched := make([]bool, len(right))
	for _, item := range left {
		found := false
		for index, candidate := range right {
			if !matched[index] && reflect.DeepEqual(item, candidate) {
				matched[index] = true
				found = true
				break
			}
		}
		if !found {
			return false
		}
	}
	return true
}

func legacyLineKeyCollapse(items []DetectedCapability) []DetectedCapability {
	seen := map[string]bool{}
	var out []DetectedCapability
	for _, item := range items {
		key := fmt.Sprintf("%s\x00%d\x00%s\x00%s", item.File, item.Line, item.Capability, item.Evidence)
		if !seen[key] {
			seen[key] = true
			out = append(out, item)
		}
	}
	return out
}

func mustSourceFilename(t *testing.T) string {
	t.Helper()
	_, filename, _, ok := runtime.Caller(0)
	if !ok {
		t.Fatal("runtime.Caller could not locate ordering_test.go")
	}
	resolved, err := filepath.EvalSymlinks(filename)
	if err != nil {
		t.Fatal(err)
	}
	return resolved
}

func exitCode(err error) int {
	if err == nil {
		return 0
	}
	if exit, ok := err.(*exec.ExitError); ok {
		return exit.ExitCode()
	}
	return -1
}
