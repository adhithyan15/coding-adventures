package main

import (
	"fmt"
	"go/ast"
	"go/types"
	"strings"
	"testing"
)

type a1ScopeEventKey struct {
	file       string
	offset     int
	capability string
	evidence   string
	ordinal    int
}

func a1ScopeEvents(detections []DetectedCapability) []a1ScopeEventKey {
	keys := make([]a1ScopeEventKey, 0, len(detections))
	for _, detection := range detections {
		keys = append(keys, a1ScopeEventKey{
			file: detection.File, offset: detection.source.offset,
			capability: string(detection.Capability), evidence: detection.Evidence,
			ordinal: detection.orderOrdinal,
		})
	}
	return keys
}

func a1ExpectedScopeEvent(file, source, fragment, capability, evidence string, ordinal int) a1ScopeEventKey {
	return a1ScopeEventKey{file: file, offset: strings.Index(source, fragment), capability: capability, evidence: evidence, ordinal: ordinal}
}

type a1ScopeViolationKey struct {
	code      string
	file      string
	offset    int
	primary   string
	secondary string
	ordinal   int
}

func a1ScopeViolations(violations []Violation) []a1ScopeViolationKey {
	keys := make([]a1ScopeViolationKey, 0, len(violations))
	for _, violation := range violations {
		keys = append(keys, a1ScopeViolationKey{
			code: violation.Code, file: violation.source.path, offset: violation.source.offset,
			primary: violation.sortPrimary, secondary: violation.sortSecondary, ordinal: violation.ordinalOrder,
		})
	}
	return keys
}

func a1ExpectedCAP001(events []a1ScopeEventKey) []a1ScopeViolationKey {
	var keys []a1ScopeViolationKey
	for _, event := range events {
		if event.capability == "net:*:*" {
			keys = append(keys, a1ScopeViolationKey{
				code: "CAP001", file: event.file, offset: event.offset,
				primary: event.capability, secondary: event.evidence, ordinal: event.ordinal,
			})
		}
	}
	return keys
}

func a1SmallContextSource(packageName, helperName, target string, closes int) string {
	var source strings.Builder
	fmt.Fprintf(&source, "package %s\nimport \"net\"\n", packageName)
	fmt.Fprintf(&source, "func %s(conn net.Conn) net.Conn { return conn }\n", helperName)
	fmt.Fprintf(&source, "func use%s() {\n\tconn, _ := net.Dial(\"tcp\", %q)\n\tresult := %s(conn)\n", helperName, target, helperName)
	for range closes {
		source.WriteString("\t_ = result.Close()\n")
	}
	source.WriteString("}\n")
	return source.String()
}

func a1ManifestWithTestConnects() []byte {
	return []byte(`{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"192.0.2.11:4011","justification":"The internal context dials its fixed fixture endpoint."},{"category":"net","action":"connect","target":"198.51.100.22:4022","justification":"The external context dials its fixed fixture endpoint."}],"justification":"Test checker contexts dial fixed fixture endpoints."}`)
}

func analyzeA1TestContextsWithSmallLimit(t *testing.T, internalCloses, externalCloses int, reverseContexts bool) AnalysisResult {
	return analyzeA1TestContextsWithLimits(t, internalCloses, externalCloses, reverseContexts, helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 4})
}

func analyzeA1TestContextsWithLimits(t *testing.T, internalCloses, externalCloses int, reverseContexts bool, limits helperAnalysisLimits) AnalysisResult {
	result, _ := analyzeA1TestContextsWithBudgetDetails(t, internalCloses, externalCloses, reverseContexts, limits)
	return result
}

func analyzeA1TestContextsWithBudgetDetails(t *testing.T, internalCloses, externalCloses int, reverseContexts bool, limits helperAnalysisLimits) (AnalysisResult, *helperScopeBudgets) {
	t.Helper()
	internalSource := a1SmallContextSource("fixture", "internalIdentity", "192.0.2.11:4011", internalCloses)
	externalSource := a1SmallContextSource("fixture_test", "externalIdentity", "198.51.100.22:4022", externalCloses)
	fset, files, infos, contexts := typecheckMixedHelperContexts(t, internalSource, externalSource)
	if reverseContexts {
		contexts[0], contexts[1] = contexts[1], contexts[0]
	}
	scope := &sourceScope{
		name: "tests", files: files, fset: fset, typedContexts: contexts,
		manifestData: a1ManifestWithTestConnects(), manifestPresent: true,
	}
	_ = infos // the coordinator consumes context-local type maps, not a merged checker map.
	return analyzeSourceScopeWithBudgetDetails(".", "go/export-fixture", "tests", scope, &typeExportBundle{}, nil, nil, true, limits)
}

func a1ProductionPositiveWithSmallLimit(t *testing.T) AnalysisResult {
	t.Helper()
	source := `package fixture
import "net"
func productionIdentity(conn net.Conn) net.Conn { return conn }
func productionUse() {
	conn, _ := net.Dial("tcp", "203.0.113.9:443")
	result := productionIdentity(conn)
	_ = result.Close()
}
`
	fset, file, info := typecheckHelperSource(t, source)
	files := map[string]*ast.File{"production.go": file}
	infos := map[string]*types.Info{"production.go": info}
	context := netTypedContext{name: "production", files: files, infos: infos, owners: map[string]string{"production.go": "production"}, complete: true}
	scope := &sourceScope{
		name: "production", files: files, fset: fset, typedContexts: []netTypedContext{context},
		helperOwnerLedger: newHelperOwnerLedger("production", defaultHelperOwnerLimits()),
		manifestData:      []byte(`{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"203.0.113.9:443","justification":"The production fixture dials its declared endpoint."}],"justification":"Production dials a declared fixture endpoint."}`),
		manifestPresent:   true,
	}
	limits := helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 4}
	return analyzeSourceScopeWithLimits(".", "go/export-fixture", "production", scope, &typeExportBundle{}, nil, nil, true, limits)
}

func TestA1OwnerContextCoordinatorSharesOccurrenceBudgetAndRollsBack(t *testing.T) {
	boundary, boundaryBudgets := analyzeA1TestContextsWithBudgetDetails(t, 1, 1, false, helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 4})
	if !boundary.Passed() || len(boundary.Errors) != 0 || len(boundary.Violations) != 0 || len(boundary.Detected) != 2 {
		t.Fatalf("four admitted occurrences should retain two declared precise acquisitions: %+v", boundary)
	}
	internalBoundary := a1SmallContextSource("fixture", "internalIdentity", "192.0.2.11:4011", 1)
	externalBoundary := a1SmallContextSource("fixture_test", "externalIdentity", "198.51.100.22:4022", 1)
	wantBoundary := []a1ScopeEventKey{
		a1ExpectedScopeEvent("external_test.go", externalBoundary, "net.Dial", "net:connect:198.51.100.22:4022", "net.Dial connect call", 0),
		a1ExpectedScopeEvent("internal_test.go", internalBoundary, "net.Dial", "net:connect:192.0.2.11:4011", "net.Dial connect call", 0),
	}
	if got := a1ScopeEvents(boundary.Detected); fmt.Sprint(got) != fmt.Sprint(wantBoundary) {
		t.Fatalf("exact boundary event ledger=%+v want=%+v", got, wantBoundary)
	}
	if boundaryBudgets == nil || boundaryBudgets.resultOccurrenceCount != 4 || boundaryBudgets.resultOccurrenceAttempted != 0 {
		t.Fatalf("four occurrence admissions and no attempted fifth: %+v", boundaryBudgets)
	}

	refused, refusedBudgets := analyzeA1TestContextsWithBudgetDetails(t, 2, 1, false, helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 4})
	if refused.Passed() || len(refused.Errors) != 1 || !strings.Contains(refused.Errors[0], "result-occurrence index storage count 5 exceeds 4") {
		t.Fatalf("fifth occurrence must refuse the test scope once: %+v", refused)
	}
	if len(refused.Detected) != 10 || len(refused.Violations) != 8 {
		t.Fatalf("scope refusal ledger has %d detections/%d CAP001, want 10/8: %+v", len(refused.Detected), len(refused.Violations), refused)
	}
	wantRefusal := "internal_test.go:8: result-occurrence index storage count 5 exceeds 4 scope=tests context=internal-tests occurrence={file=internal_test.go offset=226 object={package=example.test/fixture#internal-tests file=internal_test.go offset=168 kind=local ordinal=-1 name=result} role=read}"
	if refused.Errors[0] != wantRefusal {
		t.Fatalf("literal fifth-occurrence diagnostic=%q want=%q", refused.Errors[0], wantRefusal)
	}
	if refusedBudgets == nil || refusedBudgets.resultOccurrenceCount != 4 || refusedBudgets.resultOccurrenceAttempted != 5 {
		t.Fatalf("four occurrence admissions and attempted fifth: %+v", refusedBudgets)
	}
	internalRefused := a1SmallContextSource("fixture", "internalIdentity", "192.0.2.11:4011", 2)
	externalRefused := a1SmallContextSource("fixture_test", "externalIdentity", "198.51.100.22:4022", 1)
	wantRefused := []a1ScopeEventKey{
		a1ExpectedScopeEvent("external_test.go", externalRefused, "net.Dial", "net:connect:198.51.100.22:4022", "net.Dial connect call", 0),
		{file: "external_test.go", offset: strings.Index(externalRefused, "externalIdentity(conn)") + len("externalIdentity("), capability: "net:*:*", evidence: "network handle escapes to an unclassified call", ordinal: 0},
		{file: "external_test.go", offset: strings.Index(externalRefused, "result.Close()"), capability: "net:*:*", evidence: "network handle has unresolved origin or operation", ordinal: 0},
		{file: "external_test.go", offset: strings.Index(externalRefused, "result.Close()"), capability: "net:*:*", evidence: "unclassified net operation", ordinal: 0},
		a1ExpectedScopeEvent("internal_test.go", internalRefused, "net.Dial", "net:connect:192.0.2.11:4011", "net.Dial connect call", 0),
		{file: "internal_test.go", offset: strings.Index(internalRefused, "internalIdentity(conn)") + len("internalIdentity("), capability: "net:*:*", evidence: "network handle escapes to an unclassified call", ordinal: 0},
		{file: "internal_test.go", offset: strings.Index(internalRefused, "result.Close()"), capability: "net:*:*", evidence: "network handle has unresolved origin or operation", ordinal: 0},
		{file: "internal_test.go", offset: strings.Index(internalRefused, "result.Close()"), capability: "net:*:*", evidence: "unclassified net operation", ordinal: 0},
		{file: "internal_test.go", offset: strings.LastIndex(internalRefused, "result.Close()"), capability: "net:*:*", evidence: "network handle has unresolved origin or operation", ordinal: 0},
		{file: "internal_test.go", offset: strings.LastIndex(internalRefused, "result.Close()"), capability: "net:*:*", evidence: "unclassified net operation", ordinal: 0},
	}
	gotRefused := a1ScopeEvents(refused.Detected)
	if fmt.Sprint(gotRefused) != fmt.Sprint(wantRefused) {
		t.Fatalf("refusal ordered semantic event ledger=%+v want=%+v", gotRefused, wantRefused)
	}
	if got, want := a1ScopeViolations(refused.Violations), a1ExpectedCAP001(wantRefused); fmt.Sprint(got) != fmt.Sprint(want) {
		t.Fatalf("ordered CAP001 ledger=%+v want=%+v", got, want)
	}
	for _, detection := range refused.Detected {
		if detection.Capability == "net:*:*" && len(detection.orderToken) != 0 {
			t.Fatalf("scope refusal leaked A1-only origin sort metadata: %+v", detection)
		}
	}

	production := a1ProductionPositiveWithSmallLimit(t)
	if !production.Passed() || len(production.Detected) != 1 || len(production.Violations) != 0 || !hasDetection(production.Detected, "net:connect:203.0.113.9:443") {
		t.Fatalf("independent production budget/refinement was affected by test refusal: %+v", production)
	}

	reversed := analyzeA1TestContextsWithSmallLimit(t, 2, 1, true)
	if fmt.Sprint(a1ScopeEvents(reversed.Detected)) != fmt.Sprint(a1ScopeEvents(refused.Detected)) || fmt.Sprint(reversed.Errors) != fmt.Sprint(refused.Errors) || fmt.Sprint(a1ScopeViolations(reversed.Violations)) != fmt.Sprint(a1ScopeViolations(refused.Violations)) {
		t.Fatalf("reversing checker-context visitation changed the refusal result: forward=%+v reversed=%+v", refused, reversed)
	}
}

func TestA1OwnerContextCoordinatorSharesOriginBudgetAndRollsBack(t *testing.T) {
	limits := helperAnalysisLimits{originStateEntries: 6, resultOccurrences: 100}
	boundary, boundaryBudgets := analyzeA1TestContextsWithBudgetDetails(t, 2, 1, false, limits)
	if !boundary.Passed() || len(boundary.Errors) != 0 || len(boundary.Violations) != 0 || len(boundary.Detected) != 2 {
		t.Fatalf("six origin states across two contexts should fit and retain both precise acquisitions: %+v", boundary)
	}
	internal := a1SmallContextSource("fixture", "internalIdentity", "192.0.2.11:4011", 2)
	external := a1SmallContextSource("fixture_test", "externalIdentity", "198.51.100.22:4022", 1)
	wantBoundary := []a1ScopeEventKey{
		a1ExpectedScopeEvent("external_test.go", external, "net.Dial", "net:connect:198.51.100.22:4022", "net.Dial connect call", 0),
		a1ExpectedScopeEvent("internal_test.go", internal, "net.Dial", "net:connect:192.0.2.11:4011", "net.Dial connect call", 0),
	}
	if got := a1ScopeEvents(boundary.Detected); fmt.Sprint(got) != fmt.Sprint(wantBoundary) {
		t.Fatalf("six-state exact boundary event ledger=%+v want=%+v", got, wantBoundary)
	}
	if boundaryBudgets == nil || boundaryBudgets.originStateCount != 6 || boundaryBudgets.originStateAttempted != 0 {
		t.Fatalf("six origin-state admissions and no attempted seventh: %+v", boundaryBudgets)
	}

	limits.originStateEntries = 5
	refused, refusedBudgets := analyzeA1TestContextsWithBudgetDetails(t, 2, 1, false, limits)
	wantError := "origin-state storage count 6 exceeds 5 scope=tests context=internal-tests slot={package=example.test/fixture#internal-tests file=internal_test.go offset=51 kind=parameter ordinal=0 name=conn} token={scope=tests file=internal_test.go offset=132 kind=connection action=connect target=192.0.2.11:4011 result=0}"
	if refused.Passed() || len(refused.Errors) != 1 || refused.Errors[0] != wantError {
		t.Fatalf("sixth shared origin state must report the first logical crossing and exact owner key: %+v", refused)
	}
	if refusedBudgets == nil || refusedBudgets.originStateCount != 5 || refusedBudgets.originStateAttempted != 6 {
		t.Fatalf("five admitted origin states and attempted sixth: %+v", refusedBudgets)
	}
	if len(refused.Detected) != 10 || len(refused.Violations) != 8 {
		t.Fatalf("origin refusal ledger has %d detections/%d CAP001, want 10/8: %+v", len(refused.Detected), len(refused.Violations), refused)
	}
	wantRefused := []a1ScopeEventKey{
		a1ExpectedScopeEvent("external_test.go", external, "net.Dial", "net:connect:198.51.100.22:4022", "net.Dial connect call", 0),
		{file: "external_test.go", offset: strings.Index(external, "externalIdentity(conn)") + len("externalIdentity("), capability: "net:*:*", evidence: "network handle escapes to an unclassified call", ordinal: 0},
		{file: "external_test.go", offset: strings.Index(external, "result.Close()"), capability: "net:*:*", evidence: "network handle has unresolved origin or operation", ordinal: 0},
		{file: "external_test.go", offset: strings.Index(external, "result.Close()"), capability: "net:*:*", evidence: "unclassified net operation", ordinal: 0},
		a1ExpectedScopeEvent("internal_test.go", internal, "net.Dial", "net:connect:192.0.2.11:4011", "net.Dial connect call", 0),
		{file: "internal_test.go", offset: strings.Index(internal, "internalIdentity(conn)") + len("internalIdentity("), capability: "net:*:*", evidence: "network handle escapes to an unclassified call", ordinal: 0},
		{file: "internal_test.go", offset: strings.Index(internal, "result.Close()"), capability: "net:*:*", evidence: "network handle has unresolved origin or operation", ordinal: 0},
		{file: "internal_test.go", offset: strings.Index(internal, "result.Close()"), capability: "net:*:*", evidence: "unclassified net operation", ordinal: 0},
		{file: "internal_test.go", offset: strings.LastIndex(internal, "result.Close()"), capability: "net:*:*", evidence: "network handle has unresolved origin or operation", ordinal: 0},
		{file: "internal_test.go", offset: strings.LastIndex(internal, "result.Close()"), capability: "net:*:*", evidence: "unclassified net operation", ordinal: 0},
	}
	if got := a1ScopeEvents(refused.Detected); fmt.Sprint(got) != fmt.Sprint(wantRefused) {
		t.Fatalf("origin refusal ordered event ledger=%+v want=%+v", got, wantRefused)
	}
	if got, want := a1ScopeViolations(refused.Violations), a1ExpectedCAP001(wantRefused); fmt.Sprint(got) != fmt.Sprint(want) {
		t.Fatalf("origin refusal ordered CAP001 ledger=%+v want=%+v", got, want)
	}
	for _, detection := range refused.Detected {
		if detection.Capability == "net:*:*" && len(detection.orderToken) != 0 {
			t.Fatalf("origin refusal leaked A1-only origin sort metadata: %+v", detection)
		}
	}
}

func TestA1ScopeBudgetReportsFirstLogicalOriginCrossing(t *testing.T) {
	budget := newHelperScopeBudgets(helperAnalysisLimits{originStateEntries: 5, resultOccurrences: 1})
	if !budget.admitOriginStateBatch(4) {
		t.Fatal("four origin states should fit below the cap of five")
	}
	if budget.admitOriginStateBatch(2) {
		t.Fatal("two additional origin states should exceed the cap of five")
	}
	if budget.originStateCount != 4 {
		t.Fatalf("refused batch must not mutate admitted state count: got %d, want 4", budget.originStateCount)
	}
	if got, want := budget.originStateAttempted, 6; got != want {
		t.Fatalf("first logical crossing = %d, want %d", got, want)
	}

	maxInt := int(^uint(0) >> 1)
	if got := firstHelperBudgetCrossing(maxInt, maxInt); got != maxInt {
		t.Fatalf("saturated crossing at MaxInt = %d, want %d", got, maxInt)
	}
}
