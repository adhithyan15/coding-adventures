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
