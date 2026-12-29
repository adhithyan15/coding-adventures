package main

// The detection tables are the analyzer's knowledge base. Whoever can edit them
// can make a capability invisible, so the only thing handed out is a copy
// (CLAUDE.md rule 20; issue #24244). These tests deface the copy and check that
// the analyzer still sees exactly what it saw before.
//
// That the tables themselves cannot be named from outside the package is the
// compiler's job: importRules and callRules are unexported.

import (
	"go/ast"
	"go/parser"
	"go/token"
	"reflect"
	"testing"
)

func detectFrozenFixture(t *testing.T) []DetectedCapability {
	t.Helper()
	const source = `package fixture
import (
	"math/rand"
	"net"
	"os"
)
func f() { _, _ = os.ReadFile("x"); _ = rand.Int(); _, _ = net.Dial("tcp", "example.com:80") }
`
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, "fixture.go", source, parser.ParseComments)
	if err != nil {
		t.Fatal(err)
	}
	return DetectCapabilities(fset, map[string]*ast.File{"fixture.go": file})
}

func TestMutatingRuleCopiesDoesNotChangeDetection(t *testing.T) {
	before := detectFrozenFixture(t)
	if len(before) < 3 {
		t.Fatalf("fixture should trip import and call rules, got %v", before)
	}
	wantImports, wantCalls := ImportRules(), CallRules()

	imports, calls := ImportRules(), CallRules()
	for i := range imports {
		imports[i] = importCapabilityRule{}
	}
	for i := range calls {
		calls[i] = callCapabilityRule{}
	}
	_ = append(imports[:0], importCapabilityRule{ImportPath: "os"})
	_ = append(calls[:0], callCapabilityRule{ImportPath: "os"})

	if got := ImportRules(); !reflect.DeepEqual(got, wantImports) {
		t.Errorf("ImportRules changed: %v", got)
	}
	if got := CallRules(); !reflect.DeepEqual(got, wantCalls) {
		t.Errorf("CallRules changed: %v", got)
	}
	if after := detectFrozenFixture(t); !reflect.DeepEqual(after, before) {
		t.Errorf("detection changed:\nbefore %v\nafter  %v", before, after)
	}
}
