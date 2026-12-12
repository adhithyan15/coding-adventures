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

func a1HelperByName(analysis *directHelperAnalysis, name string) *directHelperFunction {
	for _, function := range analysis.functions {
		if function.object.Name() == name {
			return function
		}
	}
	return nil
}

// The adjacent acyclic case is a positive control: local acquisition plus a
// direct recursive edge must invalidate the same formal summary, while the
// nonrecursive helper remains eligible.
func TestA1CycleGraphIncludesLocalOriginEdges(t *testing.T) {
	for _, fixture := range []struct {
		name      string
		recursive bool
		wantSafe  bool
	}{
		{name: "acyclic-control", wantSafe: true},
		{name: "local-origin-cycle", recursive: true, wantSafe: false},
	} {
		t.Run(fixture.name, func(t *testing.T) {
			call := "_ = local.Close()"
			if fixture.recursive {
				call = "if depth > 0 { visit(local, depth-1) }; _ = local.Close()"
			}
			source := `package fixture
import "net"
func visit(conn net.Conn, depth int) {
    local, _ := net.Dial("tcp", "192.0.2.31:4031")
    ` + call + `
    _ = conn.Close()
}
func caller() { conn, _ := net.Dial("tcp", "198.51.100.31:4031"); visit(conn, 1) }
`
			fset, file, info := typecheckHelperSource(t, source)
			analysis := analyzeDirectHelperSummaries("production", map[string]*ast.File{"fixture.go": file}, map[string]*types.Info{"fixture.go": info}, fset)
			function := a1HelperByName(analysis, "visit")
			if function == nil {
				t.Fatal("visit helper was not inventoried")
			}
			if function.params[0].safe != fixture.wantSafe {
				t.Fatalf("visit formal safety = %v, want %v; helper call graph=%d complete callsites=%d", function.params[0].safe, fixture.wantSafe, len(function.calls), len(analysis.callSites))
			}
		})
	}
}

// A local alias chain must preserve an unknown alternative after the first
// known-origin pass is reset. The fully known adjacent case proves that the
// fixture still exercises a useful precise flow.
func TestA1UnknownAlternativeSurvivesLocalAliasChain(t *testing.T) {
	for _, fixture := range []struct {
		name        string
		unknownCall bool
		wantUnknown bool
	}{
		{name: "fully-known-control", wantUnknown: false},
		{name: "known-plus-unknown-alias", unknownCall: true, wantUnknown: true},
	} {
		t.Run(fixture.name, func(t *testing.T) {
			unknownCaller := ""
			if fixture.unknownCall {
				unknownCaller = "func unknownCaller(conn net.Conn) { outer(conn) }"
			}
			source := `package fixture
import "net"
func identity(conn net.Conn) net.Conn { return conn }
func inner(conn net.Conn) { _ = conn.Close() }
func outer(conn net.Conn) { alias := identity(conn); inner(alias) }
` + unknownCaller + `
func knownCaller() {
    known, _ := net.Dial("tcp", "192.0.2.32:4032")
    outer(known)
    inner(known)
}
`
			fset, file, info := typecheckHelperSource(t, source)
			scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
			flow := buildHelperOriginFlow(scope, map[string]*types.Info{"fixture.go": info})
			function := a1HelperByName(flow.analysis, "inner")
			if function == nil {
				t.Fatal("inner helper was not inventoried")
			}
			if got := flow.unknownParameters[function.params[0]]; got != fixture.wantUnknown {
				t.Fatalf("consume unknown contribution = %v, want %v; tokens=%v", got, fixture.wantUnknown, flow.objects[function.params[0].object])
			}
			detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
			wantEvents := make(map[int]string)
			if fixture.wantUnknown {
				ast.Inspect(file, func(node ast.Node) bool {
					call, ok := node.(*ast.CallExpr)
					if !ok {
						return true
					}
					if selector, ok := call.Fun.(*ast.SelectorExpr); ok && selector.Sel.Name == "Close" {
						if receiver, ok := selector.X.(*ast.Ident); ok && receiver.Name == "conn" {
							wantEvents[fset.Position(call.Pos()).Offset] = "network handle has unresolved origin or operation"
						}
					}
					if callee, ok := call.Fun.(*ast.Ident); ok && callee.Name == "inner" && len(call.Args) == 1 {
						if argument, ok := call.Args[0].(*ast.Ident); ok && argument.Name == "alias" {
							wantEvents[fset.Position(argument.Pos()).Offset] = "network handle escapes to an unclassified call"
						}
					}
					return true
				})
			}
			for _, finding := range detected {
				if evidence, expected := wantEvents[finding.source.offset]; expected && finding.Evidence == evidence {
					delete(wantEvents, finding.source.offset)
				}
			}
			if len(wantEvents) != 0 {
				t.Fatalf("downstream source events missing at exact offsets %v; detections=%+v", wantEvents, detected)
			}
			if !fixture.wantUnknown {
				tokens := flow.objects[function.params[0].object]
				if len(tokens) != 1 {
					t.Fatalf("fully known control origin count = %d, want one; tokens=%v", len(tokens), tokens)
				}
				for token := range tokens {
					if token.target != "192.0.2.32:4032" {
						t.Fatalf("fully known control origin = %q, want 192.0.2.32:4032", token.target)
					}
				}
			}
		})
	}
}

// A non-handle first result must not shift the direct handle return away from
// its declared result ordinal. This is the green companion to the tuple
// ValueSpec red regression.
func TestA1TupleReturnRetainsDeclaredHandleOrdinal(t *testing.T) {
	source := `package fixture
import "net"
func relay(conn net.Conn) (error, net.Conn) { return nil, conn }
func caller() {
    known, _ := net.Dial("tcp", "192.0.2.33:4033")
    err, result := relay(known)
    _ = err
    _ = result.Close()
}


`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	flow := buildHelperOriginFlow(scope, map[string]*types.Info{"fixture.go": info})
	var resultObject types.Object
	for ident, object := range info.Defs {
		if ident.Name == "result" {
			resultObject = object
		}
	}
	if resultObject == nil {
		t.Fatal("typed result object was not found")
	}
	if flow.unknownObjects[resultObject] {
		t.Fatal("result slot 1 of relay was marked unknown")
	}
	tokens := flow.objects[resultObject]
	if len(tokens) != 1 {
		t.Fatalf("result slot 1 origin count = %d, want one; tokens=%v", len(tokens), tokens)
	}
	for token := range tokens {
		if token.target != "192.0.2.33:4033" {
			t.Fatalf("result slot 1 target = %q, want 192.0.2.33:4033", token.target)
		}
	}
}

// The tuple-valued return alternative has a handle in result slot 1 but no
// known acquisition. It must poison the known direct-return alternative.
func TestA1TupleValuedReturnKeepsUnknownHandleAlternativeCoarse(t *testing.T) {
	source := `package fixture
import "net"
func fallback() (error, net.Conn) { return nil, nil }
func relay(conn net.Conn, useFallback bool) (error, net.Conn) {
    if useFallback { return nil, conn }
    return fallback()
}
func caller() {
    known, _ := net.Dial("tcp", "192.0.2.34:4034")
    err, result := relay(known, false)
    _ = err
    _ = result.Close()
}
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	detected := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
	wantOffset := -1
	ast.Inspect(file, func(node ast.Node) bool {
		call, ok := node.(*ast.CallExpr)
		if !ok {
			return true
		}
		selector, ok := call.Fun.(*ast.SelectorExpr)
		if ok && selector.Sel.Name == "Close" {
			if receiver, ok := selector.X.(*ast.Ident); ok && receiver.Name == "result" {
				wantOffset = fset.Position(call.Pos()).Offset
			}
		}
		return true
	})
	for _, finding := range detected {
		if finding.source.offset == wantOffset && finding.Capability == "net:*:*" && finding.Evidence == "network handle has unresolved origin or operation" {
			return
		}
	}
	t.Fatalf("unrepresented tuple result slot 1 must keep result.Close coarse at offset %d, got %+v", wantOffset, detected)
}

// Caller inventories include function-value references. The boundary keeps
// every owner-tagged event; overflow refuses precision but still preserves the
// complete observed event multiset, including the first over-limit reference.
func TestA1CrossScopeFunctionValueOverflowKeepsObservedFindings(t *testing.T) {
	if maxHelperCallerUses != 4096 {
		t.Fatalf("fixture assumes admitted caller inventory 4096, got %d", maxHelperCallerUses)
	}
	for _, count := range []int{4096, 4097} {
		t.Run(fmt.Sprint(count), func(t *testing.T) {
			fset := token.NewFileSet()
			root := physicalTestDir(t)
			prodName := filepath.Join(root, "fixture.go")
			testName := filepath.Join(root, "fixture_test.go")
			prodFile, err := parser.ParseFile(fset, prodName, `package fixture
import "net"
func private(conn net.Conn) { _ = conn.Close() }
`, parser.AllErrors|parser.ParseComments)
			if err != nil {
				t.Fatal(err)
			}
			var source strings.Builder
			source.WriteString("package fixture\nimport \"net\"\nfunc use() {\ncallbacks := []func(net.Conn){\n")
			for index := 0; index < count; index++ {
				source.WriteString("private,\n")
			}
			source.WriteString("}\n_ = callbacks\n}\n")
			testFile, err := parser.ParseFile(fset, testName, source.String(), parser.AllErrors|parser.ParseComments)
			if err != nil {
				t.Fatal(err)
			}
			prodInfo, testInfo := newTypesInfo(), newTypesInfo()
			config := types.Config{Importer: helperTestImporter{packages: map[string]*types.Package{"net": helperTestNetworkPackage()}}, GoVersion: "go1.26"}
			if _, err := config.Check("example.test/fixture", fset, []*ast.File{prodFile}, prodInfo); err != nil {
				t.Fatal(err)
			}
			if _, err := config.Check("example.test/fixture", fset, []*ast.File{prodFile, testFile}, testInfo); err != nil {
				t.Fatal(err)
			}
			prod := &sourceScope{name: "production", module: "example.test/fixture", fset: fset, files: map[string]*ast.File{"fixture.go": prodFile}}
			testsScope := &sourceScope{name: "tests", module: "example.test/fixture", fset: fset, files: map[string]*ast.File{"fixture_test.go": testFile}}
			context := netTypedContext{
				name: "internal-tests", files: map[string]*ast.File{"fixture.go": prodFile, "fixture_test.go": testFile},
				infos:  map[string]*types.Info{"fixture.go": testInfo, "fixture_test.go": testInfo},
				owners: map[string]string{"fixture.go": "production", "fixture_test.go": "tests"}, complete: true,
			}
			findings, errors := crossScopeHelperUses(prod, testsScope, []netTypedContext{context})
			if len(findings) != count {
				t.Fatalf("caller inventory retained %d coarse events, want %d; errors=%v", len(findings), count, errors)
			}
			if count == maxHelperCallerUses {
				if len(errors) != 0 || !prod.helperUseInventoryComplete || !testsScope.helperUseInventoryComplete {
					t.Fatalf("exact boundary outcome: errors=%v productionComplete=%v testsComplete=%v", errors, prod.helperUseInventoryComplete, testsScope.helperUseInventoryComplete)
				}
			} else if len(errors) != 1 || !strings.Contains(errors[0], "caller inventory count 4097 exceeds 4096") || prod.helperUseInventoryComplete || testsScope.helperUseInventoryComplete {
				t.Fatalf("overflow outcome: errors=%v productionComplete=%v testsComplete=%v", errors, prod.helperUseInventoryComplete, testsScope.helperUseInventoryComplete)
			}
			for index, finding := range findings {
				wantLine := index + 5
				if finding.File != "fixture_test.go" || finding.Line != wantLine || finding.Capability != "net:*:*" || finding.Evidence != "production-private helper function value from internal tests remains coarse" {
					t.Fatalf("function-value event[%d] = %+v, want test-owned coarse event at physical line %d", index, finding, wantLine)
				}
			}
		})
	}
}
