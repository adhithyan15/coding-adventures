package main

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"go/types"
	"strings"
	"testing"
)

func normativeA1Fixture(t *testing.T, limits helperOwnerLimits) (*sourceScope, *helperScopeBudgets) {
	t.Helper()
	internal := a1SmallContextSource("fixture", "internalIdentity", "192.0.2.11:4011", 1)
	external := a1SmallContextSource("fixture_test", "externalIdentity", "198.51.100.22:4022", 1)
	fset, files, _, contexts := typecheckMixedHelperContexts(t, internal, external)
	scope := &sourceScope{
		name: "tests", files: files, fset: fset, typedContexts: contexts,
		helperOwnerLedger: newHelperOwnerLedger("tests", limits),
		manifestData:      a1ManifestWithTestConnects(),
		manifestPresent:   true,
	}
	return scope, nil
}

func TestA1NormativeOwnerLedgerTwoRealCheckerContexts(t *testing.T) {
	scope, _ := normativeA1Fixture(t, defaultHelperOwnerLimits())
	findings, errors, _ := classifyNetOperationsByOwnerContextWithBudgetDetails(scope, "tests", helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 100})
	if len(errors) != 0 {
		t.Fatalf("admitted two-context control returned errors: %v", errors)
	}
	got := scope.helperOwnerLedger.counts
	want := map[string]int{"entered reachable bodies": 2, "inventory references": 2, "eligible direct calls": 2, "tracked object uses": 2, "transfer work": 16}
	for key, count := range want {
		if got[key] != count {
			t.Errorf("owner counter %q=%d want %d", key, got[key], count)
		}
	}
	if len(findings) == 0 || hasNormativeOwnerCoarseNetFinding(findings) {
		t.Fatalf("two admitted real go/types contexts should retain A1 refinement: %+v", findings)
	}
}

func TestA1NormativeOwnerLedgerFirstCrossingWithdrawsOnlyThatOwner(t *testing.T) {
	cases := []struct {
		name      string
		field     string
		limit     int
		attempted int
	}{
		{"bodies", "entered reachable bodies", 1, 2},
		{"inventory", "inventory references", 1, 2},
		{"calls", "eligible direct calls", 1, 2},
		{"tracked", "tracked object uses", 1, 2},
		{"work", "transfer work", 15, 16},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			limits := defaultHelperOwnerLimits()
			switch test.field {
			case "entered reachable bodies":
				limits.enteredBodies = test.limit
			case "inventory references":
				limits.callerUses = test.limit
			case "eligible direct calls":
				limits.directCalls = test.limit
			case "tracked object uses":
				limits.objectUses = test.limit
			case "transfer work":
				limits.transferWork = test.limit
			}
			scope, _ := normativeA1Fixture(t, limits)
			findings, errors, _ := classifyNetOperationsByOwnerContextWithBudgetDetails(scope, "tests", helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 100})
			failures := scope.helperOwnerLedger.failures()
			if len(failures) != 1 || failures[0].Counter != test.field || failures[0].Attempt != test.attempted || failures[0].Limit != test.limit {
				t.Fatalf("structured first crossing=%+v want %s %d/%d", failures, test.field, test.attempted, test.limit)
			}
			wantFile, wantOffset := normativeOwnerWitness(scope, test.field)
			if failures[0].File != wantFile || failures[0].Offset != wantOffset {
				t.Fatalf("crossing witness=%+v want registered physical event %s@%d", failures[0], wantFile, wantOffset)
			}
			if len(errors) != 1 || !strings.Contains(errors[0], test.field+" count ") || !strings.Contains(errors[0], fmt.Sprintf("count %d exceeds %d", test.attempted, test.limit)) {
				t.Fatalf("crossing diagnostic ledger=%v", errors)
			}
			if len(findings) == 0 || !hasNormativeOwnerCoarseNetFinding(findings) {
				t.Fatalf("owner refusal must withdraw tentative A1 maps and retain coarse baseline: %+v", findings)
			}
			// The tests owner refusal cannot mutate a separately allocated
			// production ledger or its completed checker proof.
			production := a1ProductionPositiveWithSmallLimit(t)
			if !production.Passed() || len(production.Detected) != 1 || !hasDetection(production.Detected, "net:connect:203.0.113.9:443") {
				t.Fatalf("tests refusal contaminated independent production proof: %+v", production)
			}
			// A second, independently parsed fixture must report the same physical
			// key despite a different TempDir root.
			secondScope, _ := normativeA1Fixture(t, limits)
			secondFindings, secondErrors, _ := classifyNetOperationsByOwnerContextWithBudgetDetails(secondScope, "tests", helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 100})
			second := secondScope.helperOwnerLedger.failures()
			if len(second) != 1 || second[0].Error() != failures[0].Error() {
				t.Fatalf("temp directory leaked into structured witness: first=%+v second=%+v", failures, second)
			}
			if fmt.Sprint(a1ScopeEvents(secondFindings)) != fmt.Sprint(a1ScopeEvents(findings)) || fmt.Sprint(secondErrors) != fmt.Sprint(errors) {
				t.Fatalf("independent source root changed owner refusal event/error ledger: first=%+v/%v second=%+v/%v", findings, errors, secondFindings, secondErrors)
			}
		})
	}
}

func normativeOwnerWitness(scope *sourceScope, counter string) (string, int) {
	for _, context := range scope.typedContexts {
		if context.name != "internal-tests" {
			continue
		}
		file := context.files["internal_test.go"]
		info := context.infos["internal_test.go"]
		var helper *ast.FuncDecl
		ast.Inspect(file, func(node ast.Node) bool {
			if declaration, ok := node.(*ast.FuncDecl); ok && declaration.Name.Name == "internalIdentity" {
				helper = declaration
				return false
			}
			return true
		})
		if helper == nil {
			return "", 0
		}
		var position token.Pos
		switch counter {
		case "entered reachable bodies":
			position = helper.Name.Pos()
		case "eligible direct calls":
			ast.Inspect(file, func(node ast.Node) bool {
				call, ok := node.(*ast.CallExpr)
				if !ok {
					return true
				}
				ident, ok := call.Fun.(*ast.Ident)
				if ok && ident.Name == "internalIdentity" {
					position = call.Pos()
					return false
				}
				return true
			})
		case "inventory references":
			ast.Inspect(file, func(node ast.Node) bool {
				ident, ok := node.(*ast.Ident)
				if ok && ident.Name == "internalIdentity" && info.Uses[ident] != nil {
					position = ident.Pos()
					return false
				}
				return true
			})
		case "tracked object uses", "transfer work":
			ast.Inspect(helper.Body, func(node ast.Node) bool {
				ident, ok := node.(*ast.Ident)
				if !ok || ident.Name != "conn" {
					return true
				}
				if _, ok := info.Uses[ident].(*types.Var); ok {
					position = ident.Pos()
					return false
				}
				return true
			})
		}
		return "internal_test.go", scope.fset.PositionFor(position, false).Offset
	}
	return "", 0
}

func TestA1NormativeRefusalPreservesNativeDetectionViolationAndErrorLedgers(t *testing.T) {
	limits := defaultHelperOwnerLimits()
	limits.transferWork = 15
	first, firstScope := normativeA1Result(t, limits, false)
	second, secondScope := normativeA1Result(t, limits, true)
	if fmt.Sprint(a1ScopeEvents(first.Detected)) != fmt.Sprint(a1ScopeEvents(second.Detected)) || fmt.Sprint(a1ScopeViolations(first.Violations)) != fmt.Sprint(a1ScopeViolations(second.Violations)) || fmt.Sprint(first.Errors) != fmt.Sprint(second.Errors) {
		t.Fatalf("context order changed native refusal ledgers: first=%+v second=%+v", first, second)
	}
	wantEvents := normativeA1ExpectedCoarseEvents()
	if fmt.Sprint(a1ScopeEvents(first.Detected)) != fmt.Sprint(wantEvents) {
		t.Fatalf("native source event ledger=%+v want independently enumerated coarse fallback=%+v", a1ScopeEvents(first.Detected), wantEvents)
	}
	wantViolations := a1ExpectedCAP001(a1ScopeEvents(first.Detected))
	if fmt.Sprint(a1ScopeViolations(first.Violations)) != fmt.Sprint(wantViolations) {
		t.Fatalf("native CAP001 ledger does not correspond exactly to coarse/refined detections: got=%+v want=%+v", a1ScopeViolations(first.Violations), wantViolations)
	}
	if len(firstScope.helperOwnerLedger.failures()) != 1 || len(secondScope.helperOwnerLedger.failures()) != 1 {
		t.Fatalf("both checker visitation orders must retain one structured first crossing: %v / %v", firstScope.helperOwnerLedger.failures(), secondScope.helperOwnerLedger.failures())
	}
	_, expectedOffset := normativeOwnerWitness(firstScope, "transfer work")
	wantError := fmt.Sprintf("internal_test.go:%d: helper summary budget exceeded: transfer work count 16 exceeds 15 (owner=tests)", expectedOffset)
	if len(first.Errors) != 1 || first.Errors[0] != wantError {
		t.Fatalf("native structured refusal diagnostic=%v want=%q", first.Errors, wantError)
	}
}

func normativeA1ExpectedCoarseEvents() []a1ScopeEventKey {
	external := a1SmallContextSource("fixture_test", "externalIdentity", "198.51.100.22:4022", 1)
	internal := a1SmallContextSource("fixture", "internalIdentity", "192.0.2.11:4011", 1)
	return []a1ScopeEventKey{
		a1ExpectedScopeEvent("external_test.go", external, "net.Dial", "net:connect:198.51.100.22:4022", "net.Dial connect call", 0),
		{file: "external_test.go", offset: strings.Index(external, "externalIdentity(conn)") + len("externalIdentity("), capability: "net:*:*", evidence: "network handle escapes to an unclassified call", ordinal: 0},
		a1ExpectedScopeEvent("external_test.go", external, "result.Close()", "net:*:*", "network handle has unresolved origin or operation", 0),
		a1ExpectedScopeEvent("external_test.go", external, "result.Close()", "net:*:*", "unclassified net operation", 0),
		a1ExpectedScopeEvent("internal_test.go", internal, "net.Dial", "net:connect:192.0.2.11:4011", "net.Dial connect call", 0),
		{file: "internal_test.go", offset: strings.Index(internal, "internalIdentity(conn)") + len("internalIdentity("), capability: "net:*:*", evidence: "network handle escapes to an unclassified call", ordinal: 0},
		a1ExpectedScopeEvent("internal_test.go", internal, "result.Close()", "net:*:*", "network handle has unresolved origin or operation", 0),
		a1ExpectedScopeEvent("internal_test.go", internal, "result.Close()", "net:*:*", "unclassified net operation", 0),
	}
}

func normativeA1Result(t *testing.T, limits helperOwnerLimits, reverse bool) (AnalysisResult, *sourceScope) {
	t.Helper()
	scope, _ := normativeA1Fixture(t, limits)
	if reverse {
		scope.typedContexts[0], scope.typedContexts[1] = scope.typedContexts[1], scope.typedContexts[0]
	}
	result, _ := analyzeSourceScopeWithBudgetDetails(".", "go/export-fixture", "tests", scope, &typeExportBundle{}, nil, nil, true, helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 100})
	return result, scope
}

func TestA1NormativeValueOnlyReferenceIsInventoryWithoutCallsite(t *testing.T) {
	source := `package fixture
import "net"
func privateHelper(conn net.Conn) { _ = conn.Close() }
var saved = privateHelper
`
	fset, file, info := typecheckHelperSource(t, source)
	limits := defaultHelperOwnerLimits()
	ledger := newHelperOwnerLedger("tests", limits)
	analysis := analyzeDirectHelperSummariesOwned("tests", map[string]*ast.File{"fixture.go": file}, map[string]*types.Info{"fixture.go": info}, fset, ledger, false, "internal-tests")
	if ledger.counts["inventory references"] != 1 || ledger.counts["eligible direct calls"] != 0 {
		t.Fatalf("value-only use must contribute inventory but no direct call: counts=%v", ledger.counts)
	}
	if len(analysis.callSites) != 0 {
		t.Fatalf("value-only reference created direct callsites: %+v", analysis.callSites)
	}
}

func TestA1NormativeStandaloneOwnerAndCoordinatorCreateTheirOwnLedgers(t *testing.T) {
	source := a1SmallContextSource("fixture", "privateIdentity", "192.0.2.55:4055", 1)
	fset, file, info := typecheckHelperSource(t, source)
	limits := defaultHelperOwnerLimits()
	limits.enteredBodies = 0
	standalone := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset, helperOwnerLedger: newHelperOwnerLedger("production", limits)}
	flow := buildHelperOriginFlow(standalone, map[string]*types.Info{"fixture.go": info})
	if flow.precisionAllowed || len(flow.supportedArgs) != 0 || len(flow.facts) != 0 || len(flow.errors) != 1 {
		t.Fatalf("standalone owner refusal must report and clear tentative proof state: %+v", flow)
	}
	if standalone.helperOwnerLedger == nil || len(standalone.helperOwnerLedger.failures()) != 1 {
		t.Fatalf("standalone invocation did not retain its fresh single-owner refusal: %+v", standalone.helperOwnerLedger)
	}

	coordScope, _ := normativeA1Fixture(t, defaultHelperOwnerLimits())
	coordScope.helperOwnerLedger = nil
	_, errors, _ := classifyNetOperationsByOwnerContextWithBudgetDetails(coordScope, "tests", helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 100})
	if len(errors) != 0 || coordScope.helperOwnerLedger == nil || coordScope.helperOwnerLedger.counts["entered reachable bodies"] != 2 {
		t.Fatalf("owner coordinator must allocate one shared ledger before staging contexts: errors=%v ledger=%+v", errors, coordScope.helperOwnerLedger)
	}
}

func TestA1NormativeProvenanceAlternativesAndReplayChargeOneTrackedUse(t *testing.T) {
	source := `package fixture
import "net"
func consume(conn net.Conn) { _ = conn.Close() }
func use() {
	left, _ := net.Dial("tcp", "192.0.2.31:4031")
	right, _ := net.Dial("tcp", "198.51.100.32:4032")
	consume(left)
	consume(right)
}
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset, helperOwnerLedger: newHelperOwnerLedger("production", defaultHelperOwnerLimits())}
	infos := map[string]*types.Info{"fixture.go": info}
	first := buildHelperOriginFlow(scope, infos)
	if first.analysis.counts.ObjectUses != 1 || scope.helperOwnerLedger.counts["tracked object uses"] != 1 {
		t.Fatalf("two origins at one syntactic tracked use must charge once: local=%+v owner=%v", first.analysis.counts, scope.helperOwnerLedger.counts)
	}
	if len(first.facts) < 2 {
		t.Fatalf("fixture failed to create distinct token/use obligations: %+v", first.facts)
	}
	before := fmt.Sprint(scope.helperOwnerLedger.counts)
	second := buildHelperOriginFlow(scope, infos)
	if fmt.Sprint(scope.helperOwnerLedger.counts) != before {
		t.Fatalf("fixed-point/build replay charged owner admissions again: before=%s after=%v", before, scope.helperOwnerLedger.counts)
	}
	if !first.precisionAllowed || !second.precisionAllowed {
		t.Fatalf("individually legal one-slot helper body lost precision on replay: first=%+v second=%+v", first, second)
	}
}

func TestA1NormativeDisjointContextsKeepSlotsAndHopsPerBodyAndPath(t *testing.T) {
	scope, _ := normativeA1Fixture(t, defaultHelperOwnerLimits())
	var slotTotal, contextHopTotal int
	limits := helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 100, trackedSlotsPerBody: 1, forwardingHops: 2}
	for _, context := range scope.typedContexts {
		contextScope := *scope
		contextScope.files = context.files
		contextScope.helperCheckerContext = context.name
		infos := context.infos
		flow := buildHelperOriginFlowWithBudgets(&contextScope, infos, newHelperScopeBudgets(limits), true)
		if flow.analysis.counts.MaxHops > maxHelperForwardingHops {
			t.Fatalf("single legal context exceeds hop cap: %d", flow.analysis.counts.MaxHops)
		}
		contextHopTotal += flow.analysis.counts.MaxHops
		for _, slots := range flow.analysis.counts.SlotsPerBody {
			if slots > maxHelperTrackedSlotsPerBody {
				t.Fatalf("single legal body exceeds slot cap: %d", slots)
			}
			slotTotal += slots
		}
	}
	if slotTotal != 2 || slotTotal <= limits.trackedSlotsPerBody || contextHopTotal != 4 || contextHopTotal <= limits.forwardingHops {
		t.Fatalf("fixture should have legal disjoint slot/path maxima whose naive sum exceeds isolated small limits: slots=%d hopSum=%d", slotTotal, contextHopTotal)
	}
	if len(scope.helperOwnerLedger.failures()) != 0 {
		t.Fatalf("disjoint legal contexts were incorrectly added as slot/hop owner resources: %+v", scope.helperOwnerLedger.failures())
	}
}

func TestA1NormativeSingleBodySlotAndSinglePathHopCrossings(t *testing.T) {
	limits := helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 100, trackedSlotsPerBody: 1, forwardingHops: 2}
	t.Run("one body exceeds slots", func(t *testing.T) {
		source := `package fixture
import "net"
func useBoth(left, right net.Conn) { _ = left.Close(); _ = right.Close() }
func use() {
	left, _ := net.Dial("tcp", "192.0.2.41:4041")
	right, _ := net.Dial("tcp", "198.51.100.42:4042")
	useBoth(left, right)
}
`
		fset, file, info := typecheckHelperSource(t, source)
		scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset, helperOwnerLedger: newHelperOwnerLedger("production", defaultHelperOwnerLimits())}
		flow := buildHelperOriginFlowWithBudgets(scope, map[string]*types.Info{"fixture.go": info}, newHelperScopeBudgets(limits), true)
		if !flow.budgetExceeded || !strings.Contains(strings.Join(flow.errors, "\n"), "tracked slots per body count 2 exceeds 1") {
			t.Fatalf("single body should cross its local slot cap: %+v", flow)
		}
	})
	t.Run("one path exceeds hops", func(t *testing.T) {
		source := `package fixture
import "net"
func leaf(conn net.Conn) { _ = conn.Close() }
func middle(conn net.Conn) { leaf(conn) }
func top(conn net.Conn) { middle(conn) }
func use() { conn, _ := net.Dial("tcp", "192.0.2.43:4043"); top(conn) }
`
		fset, file, info := typecheckHelperSource(t, source)
		scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset, helperOwnerLedger: newHelperOwnerLedger("production", defaultHelperOwnerLimits())}
		flow := buildHelperOriginFlowWithBudgets(scope, map[string]*types.Info{"fixture.go": info}, newHelperScopeBudgets(limits), true)
		if !flow.budgetExceeded || !strings.Contains(strings.Join(flow.errors, "\n"), "forwarding hops count 3 exceeds 2") {
			t.Fatalf("single token path should cross its local hop cap: %+v", flow)
		}
	})
}

func TestA1NormativeRecheckedProductionInventoryIsCheckerKeyedOnce(t *testing.T) {
	fset, files, _, contexts := typecheckMixedHelperContexts(t,
		a1SmallContextSource("fixture", "internalIdentity", "192.0.2.11:4011", 1),
		a1SmallContextSource("fixture_test", "externalIdentity", "198.51.100.22:4022", 1))
	ledger := newHelperOwnerLedger("production", defaultHelperOwnerLimits())
	prod := &sourceScope{name: "production", files: map[string]*ast.File{}, paths: map[string]string{}, fset: fset, module: "example.test/fixture", helperOwnerLedger: ledger}
	tests := &sourceScope{name: "tests", files: files, paths: map[string]string{}, fset: fset}
	prodFile := contexts[1].files["internal_test.go"]
	prod.files["session.go"] = prodFile
	prod.paths["session.go"] = "session.go"
	// Production and internal-test checkers resolve the same source identifier
	// to distinct go/types objects. Their canonical checker keys are distinct,
	// while the production flow's local solver recheck is already inventoried.
	productionInfo := newTypesInfo()
	productionConfig := types.Config{Importer: helperTestImporter{packages: map[string]*types.Package{"net": helperTestNetworkPackage()}}, GoVersion: "go1.26"}
	if _, err := productionConfig.Check("example.test/fixture", fset, []*ast.File{prodFile}, productionInfo); err != nil {
		t.Fatal(err)
	}
	internalInfo := contexts[1].infos["internal_test.go"]
	productionContext := netTypedContext{name: "production", files: prod.files, infos: map[string]*types.Info{"session.go": productionInfo}, owners: map[string]string{"session.go": "production"}, complete: true}
	internalContext := contexts[1]
	internalContext.name = "internal-tests"
	internalContext.files = map[string]*ast.File{"session.go": prodFile}
	internalContext.infos = map[string]*types.Info{"session.go": internalInfo}
	internalContext.owners = map[string]string{"session.go": "production"}
	_, errors := crossScopeHelperUses(prod, tests, []netTypedContext{productionContext, internalContext})
	if len(errors) != 0 {
		t.Fatalf("complete checker inventory errors: %v", errors)
	}
	_ = buildHelperOriginFlow(prod, map[string]*types.Info{"session.go": productionInfo})
	if ledger.counts["inventory references"] != 2 {
		t.Fatalf("production cross-view inventory should charge one per checker, then skip local recount: %v", ledger.counts)
	}
}

func TestA1NormativePublicIntakeStillCountsTestLocalHelperUses(t *testing.T) {
	fset := token.NewFileSet()
	productionFile, err := parser.ParseFile(fset, "session.go", `package fixture
import "net"
func productionHelper(conn net.Conn) { _ = conn.Close() }
`, parser.AllErrors)
	if err != nil {
		t.Fatal(err)
	}
	testFile, err := parser.ParseFile(fset, "session_test.go", `package fixture
import "net"
func localTestHelper(conn net.Conn) { _ = conn.Close() }
func testUse() { conn, _ := net.Dial("tcp", "192.0.2.19:4019"); localTestHelper(conn) }
`, parser.AllErrors)
	if err != nil {
		t.Fatal(err)
	}
	importer := helperTestImporter{packages: map[string]*types.Package{"net": helperTestNetworkPackage()}}
	productionInfo := newTypesInfo()
	productionConfig := types.Config{Importer: importer, GoVersion: "go1.26"}
	if _, err := productionConfig.Check("example.test/fixture", fset, []*ast.File{productionFile}, productionInfo); err != nil {
		t.Fatal(err)
	}
	internalInfo := newTypesInfo()
	internalConfig := types.Config{Importer: importer, GoVersion: "go1.26"}
	if _, err := internalConfig.Check("example.test/fixture#internal-tests", fset, []*ast.File{productionFile, testFile}, internalInfo); err != nil {
		t.Fatal(err)
	}
	prodFiles := map[string]*ast.File{"session.go": productionFile}
	prodContext := netTypedContext{name: "production", files: prodFiles, infos: map[string]*types.Info{"session.go": productionInfo}, owners: map[string]string{"session.go": "production"}, complete: true}
	internalContext := netTypedContext{name: "internal-tests", files: map[string]*ast.File{"session.go": productionFile, "session_test.go": testFile}, infos: map[string]*types.Info{"session.go": internalInfo, "session_test.go": internalInfo}, owners: map[string]string{"session.go": "production", "session_test.go": "tests"}, complete: true}
	prod := &sourceScope{name: "production", files: prodFiles, fset: fset, module: "example.test/fixture", helperOwnerLedger: newHelperOwnerLedger("production", defaultHelperOwnerLimits())}
	tests := &sourceScope{name: "tests", files: map[string]*ast.File{"session_test.go": testFile}, fset: fset, helperOwnerLedger: newHelperOwnerLedger("tests", defaultHelperOwnerLimits())}
	findings, intakeErrors := crossScopeHelperUses(prod, tests, []netTypedContext{prodContext, internalContext})
	if len(findings) != 0 || len(intakeErrors) != 0 || !tests.helperUseInventoryReady || !tests.helperUseInventoryComplete {
		t.Fatalf("complete public intake control: findings=%+v errors=%v tests=%+v", findings, intakeErrors, tests)
	}
	internalScope := *tests
	internalScope.typedContexts = []netTypedContext{internalContext}
	findings, errors, _ := classifyNetOperationsByOwnerContextWithBudgetDetails(&internalScope, "tests", helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 100})
	if len(errors) != 0 || len(findings) == 0 || hasNormativeOwnerCoarseNetFinding(findings) {
		t.Fatalf("test-local helper should be inventoried and refined after public intake: findings=%+v errors=%v counts=%v", findings, errors, internalScope.helperOwnerLedger.counts)
	}
	if internalScope.helperOwnerLedger.counts["inventory references"] != 1 || internalScope.helperOwnerLedger.counts["eligible direct calls"] != 1 {
		t.Fatalf("test-owned local helper charges missing after production preflight: %v", internalScope.helperOwnerLedger.counts)
	}
}

func hasNormativeOwnerCoarseNetFinding(findings []DetectedCapability) bool {
	for _, finding := range findings {
		if finding.Capability == "net:*:*" {
			return true
		}
	}
	return false
}
