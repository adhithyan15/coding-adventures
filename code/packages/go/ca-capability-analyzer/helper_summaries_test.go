package main

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"go/types"
	"path/filepath"
	"strings"
	"testing"
)

type helperTestImporter struct {
	packages map[string]*types.Package
}

func (importer helperTestImporter) Import(path string) (*types.Package, error) {
	if pkg := importer.packages[path]; pkg != nil {
		return pkg, nil
	}
	return nil, fmt.Errorf("test importer has no package %q", path)
}

func helperTestNetworkPackage() *types.Package {
	pkg := types.NewPackage("net", "net")
	stringType := types.Typ[types.String]
	errorType := types.Universe.Lookup("error").Type()
	functionType := func(params, results []types.Type) *types.Signature {
		paramVars := make([]*types.Var, len(params))
		resultVars := make([]*types.Var, len(results))
		for index, typ := range params {
			paramVars[index] = types.NewVar(token.NoPos, pkg, fmt.Sprintf("p%d", index), typ)
		}
		for index, typ := range results {
			resultVars[index] = types.NewVar(token.NoPos, pkg, fmt.Sprintf("r%d", index), typ)
		}
		return types.NewSignatureType(nil, nil, nil, types.NewTuple(paramVars...), types.NewTuple(resultVars...), false)
	}
	method := func(name string, params, results []types.Type) *types.Func {
		return types.NewFunc(token.NoPos, pkg, name, functionType(params, results))
	}
	connMethods := []*types.Func{
		method("Read", []types.Type{types.NewSlice(stringType)}, []types.Type{types.Typ[types.Int], errorType}),
		method("Write", []types.Type{types.NewSlice(stringType)}, []types.Type{types.Typ[types.Int], errorType}),
		method("Close", nil, []types.Type{errorType}),
	}
	connInterface := types.NewInterfaceType(connMethods, nil)
	connInterface.Complete()
	connType := types.NewNamed(types.NewTypeName(token.NoPos, pkg, "Conn", nil), connInterface, nil)
	pkg.Scope().Insert(connType.Obj())
	listenerMethods := []*types.Func{
		method("Accept", nil, []types.Type{connType, errorType}),
		method("Close", nil, []types.Type{errorType}),
	}
	listenerInterface := types.NewInterfaceType(listenerMethods, nil)
	listenerInterface.Complete()
	listenerType := types.NewNamed(types.NewTypeName(token.NoPos, pkg, "Listener", nil), listenerInterface, nil)
	pkg.Scope().Insert(listenerType.Obj())
	dial := types.NewFunc(token.NoPos, pkg, "Dial", functionType([]types.Type{stringType, stringType}, []types.Type{connType, errorType}))
	pkg.Scope().Insert(dial)
	pkg.MarkComplete()
	return pkg
}

func typecheckHelperSource(t *testing.T, source string) (*token.FileSet, *ast.File, *types.Info) {
	t.Helper()
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, "fixture.go", source, parser.AllErrors|parser.ParseComments)
	if err != nil {
		t.Fatal(err)
	}
	info := newTypesInfo()
	config := types.Config{Importer: helperTestImporter{packages: map[string]*types.Package{"net": helperTestNetworkPackage()}}, GoVersion: "go1.26"}
	if _, err := config.Check("example.test/fixture", fset, []*ast.File{file}, info); err != nil {
		t.Fatal(err)
	}
	return fset, file, info
}

func typecheckMixedHelperContexts(t *testing.T, internalSource, externalSource string) (*token.FileSet, map[string]*ast.File, map[string]*types.Info, []netTypedContext) {
	t.Helper()
	fset := token.NewFileSet()
	physicalDir := t.TempDir()
	internalFile, err := parser.ParseFile(fset, filepath.Join(physicalDir, "internal_test.go"), internalSource, parser.AllErrors|parser.ParseComments)
	if err != nil {
		t.Fatal(err)
	}
	externalFile, err := parser.ParseFile(fset, filepath.Join(physicalDir, "external_test.go"), externalSource, parser.AllErrors|parser.ParseComments)
	if err != nil {
		t.Fatal(err)
	}
	internalInfo, externalInfo := newTypesInfo(), newTypesInfo()
	config := types.Config{Importer: helperTestImporter{packages: map[string]*types.Package{"net": helperTestNetworkPackage()}}, GoVersion: "go1.26"}
	if _, err := config.Check("example.test/fixture#internal-tests", fset, []*ast.File{internalFile}, internalInfo); err != nil {
		t.Fatal(err)
	}
	if _, err := config.Check("example.test/fixture_test", fset, []*ast.File{externalFile}, externalInfo); err != nil {
		t.Fatal(err)
	}
	files := map[string]*ast.File{"internal_test.go": internalFile, "external_test.go": externalFile}
	infos := map[string]*types.Info{"internal_test.go": internalInfo, "external_test.go": externalInfo}
	contexts := []netTypedContext{
		{name: "external-tests", files: map[string]*ast.File{"external_test.go": externalFile}, infos: map[string]*types.Info{"external_test.go": externalInfo}, owners: map[string]string{"external_test.go": "tests"}, complete: true},
		{name: "internal-tests", files: map[string]*ast.File{"internal_test.go": internalFile}, infos: map[string]*types.Info{"internal_test.go": internalInfo}, owners: map[string]string{"internal_test.go": "tests"}, complete: true},
	}
	return fset, files, infos, contexts
}

func helperCallNamed(file *ast.File, info *types.Info, name string) *ast.CallExpr {
	var found *ast.CallExpr
	ast.Inspect(file, func(node ast.Node) bool {
		call, ok := node.(*ast.CallExpr)
		if !ok {
			return true
		}
		ident, ok := call.Fun.(*ast.Ident)
		if !ok || ident.Name != name {
			return true
		}
		if _, ok := info.Uses[ident].(*types.Func); ok {
			found = call
		}
		return true
	})
	return found
}

func TestDirectHelperSummaryPreservesTwoOriginReturnOrdinals(t *testing.T) {
	source := `package fixture
import "net"
func forward(left, right net.Conn) (net.Conn, net.Conn) { return right, left }
func use() {
    left, _ := net.Dial("tcp", "192.0.2.11:4011")
    right, _ := net.Dial("tcp", "198.51.100.22:4022")
    first, second := forward(left, right)
    _ = first.Close()
    _ = second.Close()
}
`
	fset, file, info := typecheckHelperSource(t, source)
	analysis := analyzeDirectHelperSummaries("production", map[string]*ast.File{"fixture.go": file}, map[string]*types.Info{"fixture.go": info}, fset)
	call := helperCallNamed(file, info, "forward")
	if call == nil {
		t.Fatal("typed direct helper call was not found")
	}
	leftToken := acquisitionToken{scope: "production", file: "fixture.go", offset: strings.Index(source, `net.Dial("tcp", "192.0.2.11:4011")`), kind: "connection", action: "connect", target: "192.0.2.11:4011", resultOrdinal: 0}
	rightToken := acquisitionToken{scope: "production", file: "fixture.go", offset: strings.Index(source, `net.Dial("tcp", "198.51.100.22:4022")`), kind: "connection", action: "connect", target: "198.51.100.22:4022", resultOrdinal: 0}
	facts := analysis.mapCallOrigins(call, info, []map[acquisitionToken]struct{}{{leftToken: {}}, {rightToken: {}}})
	if len(facts) != 2 {
		t.Fatalf("per-use helper origin facts = %+v, want two", facts)
	}
	want := []helperOriginFact{
		{Token: leftToken, Function: helperFunctionKey{scope: "production", packagePath: "example.test/fixture", file: "fixture.go", offset: strings.Index(source, "forward(left")}, ParameterOrdinal: 0, ResultOrdinal: 1, Use: helperSourceUse{file: "fixture.go", offset: strings.Index(source, "return right") + len("return right, ")}},
		{Token: rightToken, Function: helperFunctionKey{scope: "production", packagePath: "example.test/fixture", file: "fixture.go", offset: strings.Index(source, "forward(left")}, ParameterOrdinal: 1, ResultOrdinal: 0, Use: helperSourceUse{file: "fixture.go", offset: strings.Index(source, "return right") + len("return ")}},
	}
	for index, expected := range want {
		if facts[index] != expected {
			t.Fatalf("per-use origin tuple[%d] = %+v, want %+v", index, facts[index], expected)
		}
	}
}

func TestDirectHelperSummaryRejectsAcceptResultTransfer(t *testing.T) {
	source := `package fixture
import "net"
func acceptAndReturn(listener net.Listener) (net.Conn, error) {
    connection, err := listener.Accept()
    return connection, err
}

func use(listener net.Listener) { _, _ = acceptAndReturn(listener) }
`
	fset, file, info := typecheckHelperSource(t, source)
	analysis := analyzeDirectHelperSummaries("tests", map[string]*ast.File{"fixture_test.go": file}, map[string]*types.Info{"fixture_test.go": info}, fset)
	call := helperCallNamed(file, info, "acceptAndReturn")
	if call == nil {
		t.Fatal("typed helper call was not found")
	}
	if facts := analysis.mapCallOrigins(call, info, []map[acquisitionToken]struct{}{{}}); len(facts) != 0 {
		t.Fatalf("Accept result transfer must remain outside A1, got facts %+v", facts)
	}
	for _, function := range analysis.functions {
		if function.object.Name() == "acceptAndReturn" && function.params[0].safe {
			t.Fatal("helper returning an Accept result must not be summarized as a listener-origin return")
		}
	}
}

func TestDirectHelperSummaryRejectsRecursiveForwarding(t *testing.T) {
	source := `package fixture
import "net"
func recursive(conn net.Conn, depth int) {
    if depth > 0 { recursive(conn, depth-1); return }
    _ = conn.Close()
}
func use(conn net.Conn) { recursive(conn, 1) }
`
	fset, file, info := typecheckHelperSource(t, source)
	analysis := analyzeDirectHelperSummaries("production", map[string]*ast.File{"fixture.go": file}, map[string]*types.Info{"fixture.go": info}, fset)
	for _, function := range analysis.functions {
		if function.object.Name() == "recursive" {
			if function.params[0].safe {
				t.Fatal("recursive tracked-handle forwarding must remain coarse")
			}
			return
		}
	}
	t.Fatal("recursive helper was not inventoried")
}

func TestDirectHelperSummaryDoesNotTreatFunctionValueAsDirectCall(t *testing.T) {
	source := `package fixture
import "net"
func consume(conn net.Conn) { _ = conn.Close() }
var callback = consume
func use(conn net.Conn) { callback(conn) }
`
	fset, file, info := typecheckHelperSource(t, source)
	analysis := analyzeDirectHelperSummaries("tests", map[string]*ast.File{"fixture_test.go": file}, map[string]*types.Info{"fixture_test.go": info}, fset)
	for _, function := range analysis.functions {
		if function.object.Name() == "consume" && function.validUses {
			t.Fatal("function-value use must invalidate direct helper inventory")
		}
	}
}

func TestDirectHelperSummaryKeepsFixtureSourceSwapVisible(t *testing.T) {
	base := `package fixture
import "net"
func forward(left, right net.Conn) (net.Conn, net.Conn) { return right, left }
`
	swapped := strings.Replace(base, "return right, left", "return left, right", 1)
	for _, fixture := range []struct {
		name        string
		source      string
		leftResult  int
		rightResult int
	}{
		{name: "expected", source: base, leftResult: 1, rightResult: 0},
		{name: "source-mutant", source: swapped, leftResult: 0, rightResult: 1},
	} {
		t.Run(fixture.name, func(t *testing.T) {
			fset, file, info := typecheckHelperSource(t, fixture.source)
			analysis := analyzeDirectHelperSummaries("production", map[string]*ast.File{"fixture.go": file}, map[string]*types.Info{"fixture.go": info}, fset)
			var object *types.Func
			for _, function := range analysis.functions {
				if function.object.Name() == "forward" {
					object = function.object
				}
			}
			if object == nil {
				t.Fatal("forward helper was not inventoried")
			}
			got := map[int]int{}
			for _, returned := range analysis.byObject[object].returns {
				got[returned.parameterOrdinal] = returned.resultOrdinal
			}
			if got[0] != fixture.leftResult || got[1] != fixture.rightResult {
				t.Fatalf("return parameter mapping = %v, want left=%d right=%d", got, fixture.leftResult, fixture.rightResult)
			}
		})
	}
}

func TestHelperOriginFlowClassifiesDirectUseAndReturnSeparately(t *testing.T) {
	source := `package fixture
import "net"
func forward(conn net.Conn) net.Conn { return conn }
func closeThroughHelper() {
    first, _ := net.Dial("tcp", "192.0.2.19:4019")
    second := forward(first)
    _ = second.Close()
}

`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
	if len(detected) != 1 || string(detected[0].Capability) != "net:connect:192.0.2.19:4019" {
		t.Fatalf("direct helper origin findings = %+v, want only exact dial capability", detected)
	}
	if len(scope.analysisErrors) != 0 {
		t.Fatalf("helper origin flow reported errors: %v", scope.analysisErrors)
	}
}

func originStateCapSource(acquisitions, aliases int) string {
	var source strings.Builder
	source.Grow(acquisitions*88 + aliases*44 + 256)
	source.WriteString("package fixture\nimport \"net\"\nfunc consume(conn net.Conn) { _ = conn.Close() }\nfunc caller() {\n")
	for index := 0; index < acquisitions; index++ {
		name := fmt.Sprintf("conn%05d", index)
		source.WriteString(fmt.Sprintf("%s, _ := net.Dial(\"tcp\", \"192.0.2.19:4019\")\n", name))
		if index != 0 {
			source.WriteString("_ = " + name + ".Close()\n")
		}
	}
	previous := "conn00000"
	for index := 0; index < aliases; index++ {
		name := fmt.Sprintf("alias%05d", index)
		source.WriteString(name + " := conn00000\n_ = " + name + ".Close()\n")
		previous = name
	}
	source.WriteString("consume(" + previous + ")\n}\n")
	return source.String()
}

func originStateTwoFormalSource() string {
	var source strings.Builder
	source.Grow(32768*88 + 32767*44 + 320)
	source.WriteString("package fixture\nimport \"net\"\nfunc consumePair(left, right net.Conn) { _ = left.Close(); _ = right.Close() }\nfunc caller() {\n")
	for index := 0; index < 32768; index++ {
		name := fmt.Sprintf("conn%05d", index)
		target := "203.0.113.3:4012"
		if index == 0 {
			target = "192.0.2.1:4011"
		} else if index == 1 {
			target = "198.51.100.2:8081"
		}
		source.WriteString(fmt.Sprintf("%s, _ := net.Dial(\"tcp\", \"%s\")\n", name, target))
		if index > 1 {
			source.WriteString("_ = " + name + ".Close()\n")
		}
	}
	previous := "conn00000"
	for index := 0; index < 32767; index++ {
		name := fmt.Sprintf("alias%05d", index)
		source.WriteString(name + " := conn00000\n_ = " + name + ".Close()\n")
		previous = name
	}
	source.WriteString("consumePair(" + previous + ", conn00001)\n}\n")
	return source.String()
}

func TestOriginStateStorageCapThroughClassifier(t *testing.T) {
	for _, fixture := range []struct {
		name         string
		aliases      int
		wantRetained int
		wantRefused  bool
	}{
		{name: "exact-boundary", aliases: maxHelperOriginStateEntries - 32768 - 1, wantRetained: maxHelperOriginStateEntries},
		{name: "plus-one", aliases: maxHelperOriginStateEntries - 32768, wantRetained: 0, wantRefused: true},
	} {
		t.Run(fixture.name, func(t *testing.T) {
			source := originStateCapSource(32768, fixture.aliases)
			sourcePairCount := 32768 + fixture.aliases + 1 // acquisitions + aliases + consume's admitted formal
			if sourcePairCount != fixture.wantRetained && !(fixture.wantRefused && sourcePairCount == maxHelperOriginStateEntries+1) {
				t.Fatalf("independent source pair arithmetic = %d for %+v", sourcePairCount, fixture)
			}
			fset, file, info := typecheckHelperSource(t, source)
			scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
			infos := map[string]*types.Info{"fixture.go": info}
			flow := buildHelperOriginFlow(scope, infos)
			if len(flow.analysis.functions) != 1 || len(flow.analysis.callSites) != 1 {
				t.Fatalf("generated source summary graph functions=%d callsites=%d, want one each", len(flow.analysis.functions), len(flow.analysis.callSites))
			}
			function := flow.analysis.functions[0]
			slots := helperTrackedSlots(function)
			uses := 0
			bodyNodes := 0
			ast.Inspect(function.decl.Body, func(node ast.Node) bool {
				if node != nil {
					bodyNodes++
				}
				if ident, ok := node.(*ast.Ident); ok && slots[function.info.Uses[ident]] {
					uses++
				}
				return true
			})
			callerUses := len(function.allUses)
			if callerUses != 1 || len(slots) != 1 || uses != 1 || flow.tokenCreations != 32768 {
				t.Fatalf("independent source counter oracle callerUses=%d slots=%d objectUses=%d acquisitions=%d", callerUses, len(slots), uses, flow.tokenCreations)
			}
			parameterOrdinal, mapped := flow.analysis.callSites[0].argToParams[0]
			if len(flow.analysis.callSites[0].call.Args) != 1 || !mapped || parameterOrdinal != 0 {
				t.Fatalf("generated helper edge no longer has one exact argument-to-formal transfer: %+v", flow.analysis.callSites[0])
			}
			expectedWork := bodyNodes + callerUses + len(flow.analysis.callSites) + uses + uses + flow.tokenCreations
			if expectedWork >= maxHelperTransferWork {
				t.Fatalf("independent normative transfer-work oracle = %d, exceeds limit", expectedWork)
			}
			t.Logf("independent normative counters: bodies=1 caller-inventory=%d callsites=%d tracked-object-uses=%d tracked-slots=1 forwarding-hops=1 transfer-work=%d; origin-state source arithmetic=%d", callerUses, len(flow.analysis.callSites), uses, expectedWork, sourcePairCount)
			if got := len(flow.workFacts); got != fixture.wantRetained {
				t.Fatalf("retained origin-state entries after cleanup = %d, want %d", got, fixture.wantRetained)
			}
			if !fixture.wantRefused {
				if flow.analysis.counts.Work != expectedWork || flow.analysis.counts.Bodies != 1 || flow.analysis.counts.CallerUses != callerUses || flow.analysis.counts.Callsites != 1 || flow.analysis.counts.ObjectUses != uses || flow.analysis.counts.MaxHops != 1 || flow.analysis.counts.SlotsPerBody[function.key] != 1 {
					t.Fatalf("origin-state boundary counters=%+v, expected work=%d and one body/caller/call/use/slot/hop", flow.analysis.counts, expectedWork)
				}
			} else {
				t.Logf("+1 scope oracle: bodies=1 caller-inventory=%d callsites=1 tracked-object-uses=%d tracked-slots=1 forwarding-hops=1 normative-transfer-work=%d; retained after cleanup=%d source-derived attempted=%d", callerUses, uses, expectedWork, len(flow.workFacts), sourcePairCount)
			}
			if fixture.wantRefused {
				if flow.scopeBudgets == nil || flow.scopeBudgets.originStateCount != maxHelperOriginStateEntries || flow.scopeBudgets.originStateAttempted != maxHelperOriginStateEntries+1 {
					t.Fatalf("scope ledger count/attempted = %v, want %d/%d", flow.scopeBudgets, maxHelperOriginStateEntries, maxHelperOriginStateEntries+1)
				}
				if !flow.budgetExceeded || !flow.originStateRefused || flow.transferWork != 0 || len(flow.supportedArgs) != 0 || len(flow.facts) != 0 || len(flow.originsByUse) != 0 {
					t.Fatalf("+1 storage refusal retained A1 proof state or charged normative work: exceeded=%t refused=%t transferWork=%d supported=%d facts=%d origins=%d", flow.budgetExceeded, flow.originStateRefused, flow.transferWork, len(flow.supportedArgs), len(flow.facts), len(flow.originsByUse))
				}
				if len(flow.errors) != 1 || !strings.Contains(flow.errors[0], "origin-state storage count 65537 exceeds 65536") {
					t.Fatalf("storage refusal diagnostic = %v", flow.errors)
				}
				if !strings.Contains(flow.errors[0], "scope=production context=single-context") || !strings.Contains(flow.errors[0], "kind=parameter ordinal=0") {
					t.Fatalf("storage refusal lacks its canonical scope/context/slot key: %v", flow.errors)
				}
			} else if flow.budgetExceeded || flow.originStateRefused {
				t.Fatalf("exact storage boundary unexpectedly refused: %v", flow.errors)
			}
			detected := classifyNetOperations(scope, infos)
			if len(scope.analysisErrors) != len(flow.errors) {
				t.Fatalf("classifier errors = %v, want flow errors %v", scope.analysisErrors, flow.errors)
			}
			acquisitions := 0
			coarse := 0
			for _, finding := range detected {
				switch string(finding.Capability) {
				case "net:connect:192.0.2.19:4019":
					acquisitions++
				case "net:*:*":
					coarse++
				}
			}
			if acquisitions != 32768 {
				t.Fatalf("classified acquisition findings = %d, want 32768", acquisitions)
			}
			if fixture.wantRefused {
				coarseEvidence := make(map[string]int)
				for _, finding := range detected {
					if string(finding.Capability) == "net:*:*" {
						coarseEvidence[finding.Evidence]++
					}
				}
				if coarse != 3 || coarseEvidence["unclassified net operation"] != 1 || coarseEvidence["network handle has unresolved origin or operation"] != 1 || coarseEvidence["network handle escapes to an unclassified call"] != 1 || len(scope.analysisErrors) != 1 {
					var coarseFindings []DetectedCapability
					for _, finding := range detected {
						if string(finding.Capability) == "net:*:*" {
							coarseFindings = append(coarseFindings, finding)
						}
					}
					t.Fatalf("+1 classifier result coarse=%d findings=%+v errors=%v, want retained coarse helper operation/argument findings and one storage refusal", coarse, coarseFindings, scope.analysisErrors)
				}
			} else if coarse != 0 || len(scope.analysisErrors) != 0 {
				t.Fatalf("boundary classifier result coarse=%d errors=%v, want no coarse findings or errors", coarse, scope.analysisErrors)
			}
			if !fixture.wantRefused {
				testScope := &sourceScope{name: "tests", files: scope.files, fset: fset}
				testFlow := buildHelperOriginFlow(testScope, infos)
				if len(testFlow.workFacts) != maxHelperOriginStateEntries || testFlow.originStateRefused || testFlow.analysis.scope != "tests" {
					t.Fatalf("independent test-scope cap did not reset: entries=%d refused=%t scope=%s", len(testFlow.workFacts), testFlow.originStateRefused, testFlow.analysis.scope)
				}
			}
		})
	}
}

func TestOriginStateBatchRefusalIsOrderedAndPreInsertion(t *testing.T) {
	analysis := &directHelperAnalysis{scope: "production", fset: token.NewFileSet()}
	slot := types.NewVar(token.NoPos, nil, "local", types.Typ[types.Int])
	flow := &helperOriginFlow{
		analysis:         analysis,
		objects:          make(map[types.Object]helperTokenSet),
		workFacts:        make(map[helperOriginSlotFact]bool, maxHelperOriginStateEntries),
		supportedArgs:    make(map[*ast.CallExpr]map[int]bool),
		originsByUse:     make(map[helperSourceUse]handleOrigin),
		certifiedObjects: make(map[types.Object]bool),
		precisionAllowed: true,
	}
	for index := 0; index < maxHelperOriginStateEntries-1; index++ {
		flow.workFacts[helperOriginSlotFact{Object: slot, Token: acquisitionToken{scope: "production", file: "fixture.go", offset: index, kind: "connection", action: "connect", target: "192.0.2.1:80", resultOrdinal: 0}}] = true
	}
	otherSlot := types.NewVar(token.NoPos, nil, "other", types.Typ[types.Int])
	first := acquisitionToken{scope: "production", file: "fixture.go", offset: 70001, kind: "connection", action: "connect", target: "192.0.2.7:80", resultOrdinal: 0}
	second := acquisitionToken{scope: "production", file: "fixture.go", offset: 70002, kind: "connection", action: "connect", target: "192.0.2.8:80", resultOrdinal: 0}
	flow.supportedArgs[&ast.CallExpr{}] = map[int]bool{0: true}
	if flow.mergeTokens(otherSlot, helperTokenSet{second: {}, first: {}}) {
		t.Fatal("over-limit batch unexpectedly admitted token state")
	}
	if len(flow.workFacts) != maxHelperOriginStateEntries-1 {
		t.Fatalf("batch refusal partially admitted state: %d entries", len(flow.workFacts))
	}
	if !flow.budgetExceeded || !flow.originStateRefused || flow.transferWork != 0 || flow.precisionAllowed || len(flow.objects) != 0 || len(flow.supportedArgs) != 0 {
		t.Fatalf("batch refusal retained precision or charged normative work: exceeded=%t refused=%t transferWork=%d allowed=%t objects=%d supported=%d", flow.budgetExceeded, flow.originStateRefused, flow.transferWork, flow.precisionAllowed, len(flow.objects), len(flow.supportedArgs))
	}
	if len(flow.errors) != 1 || !strings.Contains(flow.errors[0], "count 65537 exceeds 65536") || !strings.Contains(flow.errors[0], "target=192.0.2.8:80") {
		t.Fatalf("batch refusal diagnostic did not name canonical first crossing token: %v", flow.errors)
	}
}

func TestOriginStateDiagnosticNamesCrossingInternalContext(t *testing.T) {
	internalSource := "//line virtual/alternate.go:777\n" + originStateCapSource(32768, 32768)
	externalSource := "package fixture_test\nfunc externalPlain() {}\n"
	fset, files, infos, contexts := typecheckMixedHelperContexts(t, internalSource, externalSource)
	scope := &sourceScope{name: "tests", files: files, fset: fset, typedContexts: contexts}
	flow := buildHelperOriginFlow(scope, infos)
	if len(flow.workFacts) != 0 || !flow.originStateRefused || len(flow.errors) != 1 {
		t.Fatalf("mixed-context storage cap retained entries=%d refused=%t errors=%v", len(flow.workFacts), flow.originStateRefused, flow.errors)
	}
	if flow.scopeBudgets == nil || flow.scopeBudgets.originStateCount != maxHelperOriginStateEntries || flow.scopeBudgets.originStateAttempted != maxHelperOriginStateEntries+1 {
		t.Fatalf("mixed-context scope ledger count/attempted = %v, want %d/%d", flow.scopeBudgets, maxHelperOriginStateEntries, maxHelperOriginStateEntries+1)
	}
	if flow.typedContexts["internal_test.go"] != "internal-tests" || flow.typedContexts["external_test.go"] != "external-tests" {
		t.Fatalf("typed context mapping by admitted file = %v", flow.typedContexts)
	}
	if !strings.Contains(flow.errors[0], "scope=tests context=internal-tests") || !strings.Contains(flow.errors[0], "file=internal_test.go") {
		t.Fatalf("overflow diagnostic names the wrong typed context or file: %v", flow.errors)
	}
}

func TestOriginStateTwoFormalCrossingIsSourceOrdered(t *testing.T) {
	source := originStateTwoFormalSource()
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	flow := buildHelperOriginFlow(scope, map[string]*types.Info{"fixture.go": info})
	secondTokenOffset := strings.Index(source, `net.Dial("tcp", "198.51.100.2:8081")`)
	if 32768+32767+2 != maxHelperOriginStateEntries+1 {
		t.Fatal("two-formal boundary source arithmetic changed")
	}
	if len(flow.workFacts) != 0 || !flow.originStateRefused || flow.transferWork != 0 {
		t.Fatalf("two-formal storage refusal retained entries=%d refused=%t transferWork=%d errors=%v", len(flow.workFacts), flow.originStateRefused, flow.transferWork, flow.errors)
	}
	if flow.scopeBudgets == nil || flow.scopeBudgets.originStateCount != maxHelperOriginStateEntries || flow.scopeBudgets.originStateAttempted != maxHelperOriginStateEntries+1 {
		t.Fatalf("two-formal scope ledger count/attempted = %v, want %d/%d", flow.scopeBudgets, maxHelperOriginStateEntries, maxHelperOriginStateEntries+1)
	}
	if len(flow.errors) != 1 || !strings.Contains(flow.errors[0], "kind=parameter ordinal=1") || !strings.Contains(flow.errors[0], fmt.Sprintf("file=fixture.go offset=%d kind=connection action=connect target=198.51.100.2:8081 result=0", secondTokenOffset)) {
		t.Fatalf("two-formal crossing diagnostic = %v; want ordinal 1 and the second acquisition token at offset %d", flow.errors, secondTokenOffset)
	}
	if len(flow.objects) != 0 || len(flow.depths) != 0 || len(flow.certifiedObjects) != 0 || len(flow.supportedArgs) != 0 || len(flow.facts) != 0 || len(flow.originsByUse) != 0 {
		t.Fatalf("two-formal refusal allowed post-refusal A1 writes: objects=%d depths=%d certified=%d supported=%d facts=%d origins=%d", len(flow.objects), len(flow.depths), len(flow.certifiedObjects), len(flow.supportedArgs), len(flow.facts), len(flow.originsByUse))
	}
}

func TestHelperOriginFlowReportsExactTwoOriginResultTuples(t *testing.T) {
	source := `package fixture
import "net"
func swap(left, right net.Conn) (net.Conn, net.Conn) { return right, left }
func use() {
    left, _ := net.Dial("tcp", "192.0.2.11:4011")
    right, _ := net.Dial("tcp", "198.51.100.22:4022")
    first, second := swap(left, right)
    _ = first.Close()
    _ = second.Close()
}
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	flow := buildHelperOriginFlow(scope, map[string]*types.Info{"fixture.go": info})
	want := []helperOriginFact{
		{Token: acquisitionToken{scope: "production", file: "fixture.go", offset: strings.Index(source, `net.Dial("tcp", "192.0.2.11:4011")`), kind: "connection", action: "connect", target: "192.0.2.11:4011", resultOrdinal: 0}, Function: helperFunctionKey{scope: "production", packagePath: "example.test/fixture", file: "fixture.go", offset: strings.Index(source, "swap(left")}, ParameterOrdinal: 0, ResultOrdinal: 1, Use: helperSourceUse{file: "fixture.go", offset: strings.Index(source, "return right, ") + len("return right, ")}},
		{Token: acquisitionToken{scope: "production", file: "fixture.go", offset: strings.Index(source, `net.Dial("tcp", "198.51.100.22:4022")`), kind: "connection", action: "connect", target: "198.51.100.22:4022", resultOrdinal: 0}, Function: helperFunctionKey{scope: "production", packagePath: "example.test/fixture", file: "fixture.go", offset: strings.Index(source, "swap(left")}, ParameterOrdinal: 1, ResultOrdinal: 0, Use: helperSourceUse{file: "fixture.go", offset: strings.Index(source, "return right, ") + len("return ")}},
	}
	if len(flow.facts) != len(want) {
		t.Fatalf("actual origin tuples = %+v, want %+v", flow.facts, want)
	}
	for index := range want {
		if flow.facts[index] != want[index] {
			t.Fatalf("actual origin tuple[%d] = %+v, want %+v", index, flow.facts[index], want[index])
		}
	}
}

func TestHelperOriginFlowLeavesUnmodeledCalleeCoarse(t *testing.T) {
	source := `package fixture
import "net"
type sink struct{}
func (sink) take(net.Conn) {}
func consume(conn net.Conn) { sink{}.take(conn) }
func use() {
    conn, _ := net.Dial("tcp", "198.51.100.33:4033")
    consume(conn)
}


`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
	var dial, coarseEscape bool
	for _, item := range detected {
		if string(item.Capability) == "net:connect:198.51.100.33:4033" {
			dial = true
		}
		if item.Evidence == "network handle escapes to an unclassified call" {
			coarseEscape = true
		}
	}
	if !dial || !coarseEscape {
		t.Fatalf("unmodeled helper effects must preserve both acquisition and coarse escape findings: %+v", detected)
	}
}

func TestHelperOriginFlowKeepsPrivateFunctionValueCoarse(t *testing.T) {
	source := `package fixture
import "net"
func consume(conn net.Conn) { _ = conn.Close() }
var saved = consume
func acquire() { _, _ = net.Dial("tcp", "192.0.2.41:4041"); _ = saved }
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
	for _, finding := range detected {
		if finding.Capability == "net:*:*" && strings.Contains(finding.Evidence, "function value") {
			return
		}
	}
	t.Fatalf("private helper function value must retain a coarse finding, got %+v", detected)
}

func TestHelperOriginFlowParameterReassignmentRemainsCoarse(t *testing.T) {
	source := `package fixture
import "net"
func consume(conn net.Conn) { _ = conn.Close() }
func use(conn net.Conn) { consume(conn); conn, _ = net.Dial("tcp", "192.0.2.42:4042"); _ = conn.Close() }
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
	if !hasCoarseNetFinding(detected) {
		t.Fatalf("incoming/reassigned parameter must remain coarse, got %+v", detected)
	}
}

func TestHelperOriginFlowDoesNotDischargeUnsupportedHandleResults(t *testing.T) {
	source := `package fixture
import "net"
func forward(conn net.Conn) (net.Conn, error) { return conn, nil }
func publish() net.Conn {
    conn, _ := net.Dial("tcp", "192.0.2.43:4043")
    result, _ := forward(conn)
    return result
}

func discard() {
    conn, _ := net.Dial("tcp", "192.0.2.44:4044")
    _, _ = forward(conn)
}
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
	if !hasCoarseNetFinding(detected) {
		t.Fatalf("public return and discarded helper result must keep the call edge coarse, got %+v", detected)
	}
}

func hasCoarseNetFinding(findings []DetectedCapability) bool {
	for _, finding := range findings {
		if finding.Capability == "net:*:*" {
			return true
		}
	}
	return false
}

func TestHelperOriginFlowKeepsAsyncAndCapturedHandleUsesCoarse(t *testing.T) {
	for index, source := range []string{
		`package fixture
import "net"
func consume(conn net.Conn) { _ = conn.Close() }
func use() { conn, _ := net.Dial("tcp", "192.0.2.45:4045"); go consume(conn) }
`,
		`package fixture
import "net"
func consume(conn net.Conn) { _ = conn.Close() }
func use() { conn, _ := net.Dial("tcp", "192.0.2.46:4046"); defer consume(conn) }
`,
		`package fixture
import "net"
func use() { conn, _ := net.Dial("tcp", "192.0.2.47:4047"); f := func() { _ = conn.Close() }; f() }
`,
	} {
		fset, file, info := typecheckHelperSource(t, source)
		scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
		detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
		if index < 2 && !hasCoarseNetFinding(detected) {
			t.Fatalf("asynchronous helper edge must remain coarse, got %+v for %s", detected, source)
		}
		if index == 2 && hasCoarseNetFinding(detected) {
			t.Fatalf("closure-only baseline must keep its legacy classification, got %+v", detected)
		}
	}
}

func TestHelperOriginFlowMixedKnownAndUnknownCallersRemainCoarse(t *testing.T) {
	source := `package fixture
import "net"
func inner(conn net.Conn) { _ = conn.Close() }
func middle(conn net.Conn) { inner(conn) }
func knownCaller() { conn, _ := net.Dial("tcp", "192.0.2.48:4048"); middle(conn) }
func unknownCaller(conn net.Conn) { middle(conn) }
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
	if !hasCoarseNetFinding(detected) {
		t.Fatalf("mixed known/unknown callers must retain a coarse nested finding, got %+v", detected)
	}
}

func TestHelperOriginFlowUnknownAlternativesReachEveryNestedUse(t *testing.T) {
	source := `package fixture
import "net"
func deep(conn net.Conn) { _ = conn.Close() }
func middle(conn net.Conn) { deep(conn) }
func outer(conn net.Conn) { middle(conn) }
func use(unknown net.Conn) {
    known, _ := net.Dial("tcp", "192.0.2.50:4050")
    outer(known); outer(unknown); middle(known); deep(known)
}
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
	want := map[int]bool{3: false, 4: false}
	for _, finding := range detected {
		if finding.Capability == "net:*:*" && (finding.Line == 3 || finding.Line == 4) {
			want[finding.Line] = true
		}
	}
	if !want[3] || !want[4] {
		t.Fatalf("unknown alternatives must keep deep method and middle-to-deep edge coarse, got %+v", detected)
	}
}

func TestHelperOriginFlowMixedReturnedAlternativesStayCoarse(t *testing.T) {
	source := `package fixture
import "net"
func choose(left, right net.Conn, flag bool) net.Conn { if flag { return left }; return right }
func use(unknown net.Conn) {
    known, _ := net.Dial("tcp", "192.0.2.51:4051")
    result := choose(known, unknown, true)
    _ = result.Close()
}
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
	if !hasCoarseNetFinding(detected) {
		t.Fatalf("partially known returned alternatives must remain coarse, got %+v", detected)
	}
}

func TestHelperOriginFlowRejectsBareNamedHandleReturnAlternative(t *testing.T) {
	source := `package fixture
import "net"
var global net.Conn
func choose(conn net.Conn, flag bool) (result net.Conn) { if flag { return conn }; result = global; return }
func use() {
    known, _ := net.Dial("tcp", "192.0.2.53:4053")
    result := choose(known, false)
    _ = result.Close()
}
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
	if !hasCoarseNetFinding(detected) {
		t.Fatalf("bare named-result alternative must remain coarse, got %+v", detected)
	}
}

func TestHelperOriginFlowConcreteAndNilActualsDoNotGrant(t *testing.T) {
	for _, source := range []string{
		`package fixture
import "net"
func consume(conn net.Conn) { _ = conn.Close() }
type wrapper struct { net.Conn }
func caller(conn wrapper) { consume(conn) }
`,
		`package fixture
import "net"
func consume(conn net.Conn) { _ = conn.Close() }
func caller() { consume(nil) }
`,
	} {
		fset, file, info := typecheckHelperSource(t, source)
		scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
		detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
		if !hasCoarseNetFinding(detected) {
			t.Fatalf("concrete/nil actual must not grant helper parameter origin, got %+v for %s", detected, source)
		}
	}
}

func TestHelperOriginFlowAliasChainIsDeterministic(t *testing.T) {
	source := `package fixture
import "net"
func consume(conn net.Conn) { _ = conn.Close() }
func use() {
    a, _ := net.Dial("tcp", "192.0.2.49:4049")
    b := a; c := b; d := c; e := d; f := e; g := f
    consume(g)
}
`
	fset, file, info := typecheckHelperSource(t, source)
	want := ""
	for iteration := 0; iteration < 100; iteration++ {
		scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
		got := fmt.Sprintf("%+v", classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info}))
		if iteration == 0 {
			want = got
		} else if got != want {
			t.Fatalf("classifier output changed between identical runs: first=%s run%d=%s", want, iteration, got)
		}
	}
}

func TestHelperOriginFlowRejectsFailedCrossScopeInventoryEvenWhenEmpty(t *testing.T) {
	source := `package fixture
import "net"
func consume(conn net.Conn) { _ = conn.Close() }
func use() { conn, _ := net.Dial("tcp", "192.0.2.52:4052"); consume(conn) }
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset, helperUseInventoryReady: true, helperUseInventoryComplete: false}
	flow := buildHelperOriginFlow(scope, map[string]*types.Info{"fixture.go": info})
	if flow.precisionAllowed || len(flow.supportedArgs) != 0 || len(flow.originsByUse) != 0 {
		t.Fatalf("incomplete empty cross-scope inventory granted helper precision: %+v", flow)
	}
}

func TestCrossScopePrivateHelperValueRemainsTestOwnedAndUngrantable(t *testing.T) {
	fset := token.NewFileSet()
	productionSource := `package fixture
import "net"
func privateNetworkHelper(conn net.Conn) { _ = conn.Close() }
`
	testSource := `package fixture
var savedHelper = privateNetworkHelper
`
	productionFile, err := parser.ParseFile(fset, "session.go", productionSource, parser.AllErrors)
	if err != nil {
		t.Fatal(err)
	}
	testFile, err := parser.ParseFile(fset, "session_test.go", testSource, parser.AllErrors)
	if err != nil {
		t.Fatal(err)
	}
	info := newTypesInfo()
	config := types.Config{Importer: helperTestImporter{packages: map[string]*types.Package{"net": helperTestNetworkPackage()}}, GoVersion: "go1.26"}
	if _, err := config.Check("example.test/fixture", fset, []*ast.File{productionFile, testFile}, info); err != nil {
		t.Fatal(err)
	}
	prodInfo := newTypesInfo()
	prodConfig := types.Config{Importer: helperTestImporter{packages: map[string]*types.Package{"net": helperTestNetworkPackage()}}, GoVersion: "go1.26"}
	if _, err := prodConfig.Check("example.test/fixture", fset, []*ast.File{productionFile}, prodInfo); err != nil {
		t.Fatal(err)
	}
	prod := &sourceScope{name: "production", files: map[string]*ast.File{"session.go": productionFile}, fset: fset}
	tests := &sourceScope{name: "tests", files: map[string]*ast.File{"session_test.go": testFile}, fset: fset}
	context := netTypedContext{
		name:     "internal-tests",
		files:    map[string]*ast.File{"session.go": productionFile, "session_test.go": testFile},
		infos:    map[string]*types.Info{"session.go": info, "session_test.go": info},
		owners:   map[string]string{"session.go": "production", "session_test.go": "tests"},
		complete: true,
	}
	productionContext := netTypedContext{name: "production", files: map[string]*ast.File{"session.go": productionFile}, infos: map[string]*types.Info{"session.go": prodInfo}, owners: map[string]string{"session.go": "production"}, complete: true}
	findings, errors := crossScopeHelperUses(prod, tests, []netTypedContext{productionContext, context})
	if len(findings) != 1 || findings[0].File != "session_test.go" || findings[0].Capability != "net:*:*" || !strings.Contains(findings[0].Evidence, "function value") {
		t.Fatalf("foreign private-helper finding = %+v", findings)
	}
	if len(errors) != 0 {
		t.Fatalf("classified test-owned function-value use should not be an analysis error: %v", errors)
	}
	if len(tests.helperUseInventory) != 1 {
		t.Fatalf("cross-context helper inventory = %+v, want one test-owned source use", tests.helperUseInventory)
	}
	use := tests.helperUseInventory[0]
	if use.Context != "internal-tests" || use.Owner != "tests" || use.File != "session_test.go" || use.DirectCall || use.UseObject != use.DeclarationObject {
		t.Fatalf("inventory lost context, owner, AST shape, or context-local object identity: %+v", use)
	}
	productionObject, _ := prodInfo.Defs[productionFile.Decls[1].(*ast.FuncDecl).Name].(*types.Func)
	if productionObject == nil || productionObject == use.UseObject {
		t.Fatal("inventory improperly equated go/types objects from independent checker contexts")
	}
}

func TestCrossScopeHelperInventoryRequiresCompleteContext(t *testing.T) {
	fset, productionFile, info := typecheckHelperSource(t, `package fixture
import "net"
func privateNetworkHelper(conn net.Conn) {}
`)
	prod := &sourceScope{name: "production", files: map[string]*ast.File{"session.go": productionFile}, fset: fset}
	tests := &sourceScope{name: "tests", files: map[string]*ast.File{}, fset: fset}
	context := netTypedContext{name: "internal-tests", files: map[string]*ast.File{"session.go": productionFile}, infos: map[string]*types.Info{"session.go": info}, owners: map[string]string{"session.go": "production"}, complete: false}
	findings, errors := crossScopeHelperUses(prod, tests, []netTypedContext{context})
	if len(findings) != 0 || len(errors) != 1 || !strings.Contains(errors[0], "incomplete") {
		t.Fatalf("incomplete typed context result = findings %+v, errors %v", findings, errors)
	}
}
