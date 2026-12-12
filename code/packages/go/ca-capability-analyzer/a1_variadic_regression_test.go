package main

import (
	"go/ast"
	"go/types"
	"path/filepath"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/packages/go/ca-capability-analyzer/tools/typeexports"
)

func TestTupleExpandedConcreteAndNilHandlesKeepExactCoarseSlots(t *testing.T) {
	source := `package fixture
import "net"
type concreteConn struct{}
func (concreteConn) Read([]string) (int, error) { return 0, nil }
func (concreteConn) Write([]string) (int, error) { return 0, nil }
func (concreteConn) Close() error { return nil }
func tuple() (int, concreteConn, net.Conn) { return 0, concreteConn{}, nil }
func privateHelper(code int, concrete net.Conn, nilHandle net.Conn) {}
func caller() { privateHelper(tuple()) }
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	findings := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
	var coarse []DetectedCapability
	for _, finding := range findings {
		if finding.Capability == "net:*:*" {
			coarse = append(coarse, finding)
		}
	}
	if len(coarse) != 2 {
		t.Fatalf("tuple expansion coarse event count=%d, want one per handle slot: all=%+v", len(coarse), findings)
	}
	wantOffset := strings.Index(source, "tuple())")
	gotOrdinals := map[int]bool{}
	for _, finding := range coarse {
		if finding.File != "fixture.go" || finding.source.offset != wantOffset || !strings.Contains(finding.Evidence, "tuple result ordinal") {
			t.Fatalf("tuple handle event lost exact expression owner/offset/slot: %+v wantOffset=%d", finding, wantOffset)
		}
		gotOrdinals[finding.orderOrdinal] = true
	}
	if !gotOrdinals[1] || !gotOrdinals[2] || len(gotOrdinals) != 2 {
		t.Fatalf("tuple expansion slot ordinals=%v, want [1 2]", gotOrdinals)
	}
}

func TestVariadicNetHandleObligationsPreserveActualAndSpreadSlots(t *testing.T) {
	source := `package fixture
import "net"
type concreteConn struct{}
func (concreteConn) Read([]string) (int, error) { return 0, nil }
func (concreteConn) Write([]string) (int, error) { return 0, nil }
func (concreteConn) Close() error { return nil }
func sink(...net.Conn) {}
func ignore(...*int) {}
func caller() {
	sink(concreteConn{}, nil)
	var handles []net.Conn
	sink(handles...)
	sink()
	ignore(nil)
}
`
	fset, file, info := typecheckHelperSource(t, source)
	scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
	findings := classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info})
	var coarse []DetectedCapability
	for _, finding := range findings {
		if finding.Capability == "net:*:*" {
			coarse = append(coarse, finding)
		}
	}
	if len(coarse) != 3 {
		t.Fatalf("variadic network argument event count=%d, want concrete, nil, spread: all=%+v", len(coarse), findings)
	}
	wantOffsets := map[int]bool{
		strings.Index(source, "concreteConn{}"):      true,
		strings.Index(source, "nil)\n\tvar handles"): true,
		strings.Index(source, "handles..."):          true,
	}
	gotOffsets := map[int]bool{}
	spread := false
	for _, finding := range coarse {
		gotOffsets[finding.source.offset] = true
		spread = spread || strings.Contains(finding.Evidence, "variadic spread")
	}
	if len(gotOffsets) != 3 || !spread {
		t.Fatalf("variadic obligations lost exact ordinary/spread positions: offsets=%v spread=%v events=%+v want=%v", gotOffsets, spread, coarse, wantOffsets)
	}
	for offset := range wantOffsets {
		if !gotOffsets[offset] {
			t.Fatalf("missing exact variadic event at offset %d: got=%v", offset, gotOffsets)
		}
	}
}

func TestVariadicConcreteNetHandlesWithOfflineExports(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	source := `package fixture
import (
	"net"
	"time"
)
type concreteConn struct{}
func (concreteConn) Read([]byte) (int, error) { return 0, nil }
func (concreteConn) Write([]byte) (int, error) { return 0, nil }
func (concreteConn) Close() error { return nil }
func (concreteConn) LocalAddr() net.Addr { return &net.TCPAddr{} }
func (concreteConn) RemoteAddr() net.Addr { return &net.TCPAddr{} }
func (concreteConn) SetDeadline(time.Time) error { return nil }
func (concreteConn) SetReadDeadline(time.Time) error { return nil }
func (concreteConn) SetWriteDeadline(time.Time) error { return nil }
func sink(...net.Conn) {}
func ignore(...*int) {}
func use() {
	sink(concreteConn{}, nil)
	var handles []net.Conn
	sink(handles...)
	sink()
	ignore(nil)
}
`
	writeFixture(t, root, "client.go", source)
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"The fixture tests conservative reporting for variadic network handles."}`)
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatalf("prepare offline stdlib exports: %v", err)
	}
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatalf("analyze variadic handle fixture: %v", err)
	}
	var coarse []DetectedCapability
	for _, finding := range result.Production.Detected {
		if finding.Capability == "net:*:*" {
			coarse = append(coarse, finding)
		}
	}
	if len(coarse) != 3 {
		t.Fatalf("offline type-export variadic ledger has %d coarse events, want 3: %+v", len(coarse), result.Production.Detected)
	}
	wantOffsets := map[int]bool{
		strings.Index(source, "concreteConn{}"):      true,
		strings.Index(source, "nil)\n\tvar handles"): true,
		strings.Index(source, "handles..."):          true,
	}
	gotOffsets := map[int]bool{}
	for _, finding := range coarse {
		gotOffsets[finding.source.offset] = true
	}
	if len(gotOffsets) != len(wantOffsets) {
		t.Fatalf("offline variadic events lost exact source offsets: got=%v want=%v events=%+v", gotOffsets, wantOffsets, coarse)
	}
	for offset := range wantOffsets {
		if !gotOffsets[offset] {
			t.Fatalf("offline variadic ledger missing source offset %d: %v", offset, gotOffsets)
		}
	}
	if result.Production.Passed() {
		t.Fatalf("undeclared conservative network findings should remain nonpassing: %+v", result.Production)
	}
}
