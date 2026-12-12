package main

import (
	"fmt"
	"go/ast"
	"go/types"
	"strings"
	"testing"
)

// This ledger is intentionally small and source-derived: it checks the exact
// acquisition and rejection site rather than accepting any wildcard finding
// somewhere in a mixed fixture.
type a1ResultFindingKey struct {
	file       string
	offset     int
	capability string
	evidence   string
}

func a1ResultFindingLedger(findings []DetectedCapability) []a1ResultFindingKey {
	got := make([]a1ResultFindingKey, 0, len(findings))
	for _, finding := range findings {
		got = append(got, a1ResultFindingKey{
			file: finding.File, offset: finding.source.offset,
			capability: string(finding.Capability), evidence: finding.Evidence,
		})
	}
	return got
}

func a1ResultExpectedFinding(source, marker, capability, evidence string) a1ResultFindingKey {
	offset := strings.Index(source, marker)
	if offset < 0 {
		panic("result fixture marker absent: " + marker)
	}
	return a1ResultFindingKey{file: "fixture.go", offset: offset, capability: capability, evidence: evidence}
}

func a1ResultRequireFinding(t *testing.T, got []a1ResultFindingKey, want a1ResultFindingKey) {
	t.Helper()
	for _, finding := range got {
		if finding == want {
			return
		}
	}
	t.Fatalf("missing exact result-classifier event %+v in %+v", want, got)
}

func a1ResultHasCoarseFinding(got []a1ResultFindingKey) bool {
	for _, finding := range got {
		if finding.capability == "net:*:*" {
			return true
		}
	}
	return false
}

func TestHelperResultLocalAdmissionUsesTypedReadAndWriteFacts(t *testing.T) {
	const dialCapability = "net:connect:192.0.2.61:4061"
	const dialEvidence = "net.Dial connect call"
	const coarseEvidence = "network handle escapes to an unclassified call"
	const unresolvedEvidence = "network handle has unresolved origin or operation"
	fixtures := []struct {
		name             string
		source           string
		coarseMarker     string
		coarseReceiver   string
		additionalEscape string
		wantCoarse       bool
	}{
		{
			name: "direct supported return and close",
			source: `package fixture
import "net"
func identity(conn net.Conn) net.Conn { return conn }
func use() {
	known, _ := net.Dial("tcp", "192.0.2.61:4061")
	r := identity(known)
	_ = r.Close()
}
`,
		},
		{
			name: "local reassigned after result",
			source: `package fixture
import "net"
func identity(conn net.Conn) net.Conn { return conn }
func use() {
	known, _ := net.Dial("tcp", "192.0.2.61:4061")
	r := identity(known)
	r = nil
	_ = r.Close()
}
`,
			coarseMarker: "identity(known)", coarseReceiver: "r.Close()", wantCoarse: true,
		},
		{
			name: "package scope result",
			source: `package fixture
import "net"
var result net.Conn
func identity(conn net.Conn) net.Conn { return conn }
func use() {
	known, _ := net.Dial("tcp", "192.0.2.61:4061")
	result = identity(known)
	_ = result.Close()
}
`,
			coarseMarker: "identity(known)", coarseReceiver: "result.Close()", wantCoarse: true,
		},
		{
			name: "deferred result read",
			source: `package fixture
import "net"
func identity(conn net.Conn) net.Conn { return conn }
func use() {
	known, _ := net.Dial("tcp", "192.0.2.61:4061")
	r := identity(known)
	defer r.Close()
}
`,
			coarseMarker: "identity(known)", coarseReceiver: "r.Close()", wantCoarse: true,
		},
		{
			name: "unknown downstream callee",
			source: `package fixture
import "net"
var sink func(net.Conn)
func identity(conn net.Conn) net.Conn { return conn }
func use() {
	known, _ := net.Dial("tcp", "192.0.2.61:4061")
	r := identity(known)
	sink(r)
}
`,
			coarseMarker: "identity(known)", additionalEscape: "sink(r)", wantCoarse: true,
		},
	}

	for _, fixture := range fixtures {
		t.Run(fixture.name, func(t *testing.T) {
			fset, file, info := typecheckHelperSource(t, fixture.source)
			scope := &sourceScope{name: "production", files: map[string]*ast.File{"fixture.go": file}, fset: fset}
			got := a1ResultFindingLedger(classifyNetOperations(scope, map[string]*types.Info{"fixture.go": info}))
			a1ResultRequireFinding(t, got, a1ResultExpectedFinding(fixture.source, "net.Dial", dialCapability, dialEvidence))
			if fixture.wantCoarse {
				// The rejected helper return transfers the actual handle at the
				// argument identifier. Pin its physical source byte, file, class,
				// and reason independently of any other wildcard event.
				arg := a1ResultExpectedFinding(fixture.source, fixture.coarseMarker, "net:*:*", coarseEvidence)
				arg.offset += len("identity(")
				a1ResultRequireFinding(t, got, arg)
				if fixture.coarseReceiver != "" {
					a1ResultRequireFinding(t, got, a1ResultExpectedFinding(fixture.source, fixture.coarseReceiver, "net:*:*", unresolvedEvidence))
				}
				if fixture.additionalEscape != "" {
					extra := a1ResultExpectedFinding(fixture.source, fixture.additionalEscape, "net:*:*", coarseEvidence)
					extra.offset += len("sink(")
					a1ResultRequireFinding(t, got, extra)
				}
			} else if a1ResultHasCoarseFinding(got) {
				t.Fatalf("single-write local with a supported Close read must stay precise, got %+v", got)
			}
		})
	}
}

func TestHelperOwnerLedgerReportsBothActualCallAdmissions(t *testing.T) {
	source := `package fixture
import "net"
func identity(conn net.Conn) net.Conn { return conn }
func use() {
	known, _ := net.Dial("tcp", "192.0.2.61:4061")
	r := identity(known)
	_ = r.Close()
}
`
	fset, file, info := typecheckHelperSource(t, source)
	files := map[string]*ast.File{"fixture.go": file}
	context := netTypedContext{
		name: "production", files: files,
		infos:  map[string]*types.Info{"fixture.go": info},
		owners: map[string]string{"fixture.go": "production"}, complete: true,
	}
	limits := defaultHelperOwnerLimits()
	limits.directCalls = 0
	limits.transferWork = 0
	scope := &sourceScope{
		name: "production", files: files, fset: fset, typedContexts: []netTypedContext{context},
		helperOwnerLedger: newHelperOwnerLedger("production", limits),
		manifestData:      []byte(`{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"192.0.2.61:4061","justification":"The production fixture dials its fixed endpoint."}],"justification":"The production fixture exercises typed helper admissions."}`),
		manifestPresent:   true,
	}
	result, _ := analyzeSourceScopeWithBudgetDetails(".", "go/export-fixture", "production", scope, &typeExportBundle{}, nil, nil, true, helperAnalysisLimits{originStateEntries: 100, resultOccurrences: 100})
	callOffset := strings.Index(source, "identity(known)")
	wantErrors := []string{
		fmt.Sprintf("fixture.go:%d: helper summary budget exceeded: eligible direct calls count 1 exceeds 0 (owner=production)", callOffset),
		fmt.Sprintf("fixture.go:%d: helper summary budget exceeded: transfer work count 1 exceeds 0 (owner=production)", callOffset),
	}
	if len(result.Errors) != len(wantErrors) {
		t.Fatalf("paired typed admissions produced %d errors, want %d: got=%q want=%q", len(result.Errors), len(wantErrors), result.Errors, wantErrors)
	}
	for index, want := range wantErrors {
		if result.Errors[index] != want {
			t.Fatalf("paired typed admissions error[%d]=%q want=%q", index, result.Errors[index], want)
		}
	}
	got := a1ResultFindingLedger(result.Detected)
	a1ResultRequireFinding(t, got, a1ResultExpectedFinding(source, "net.Dial", "net:connect:192.0.2.61:4061", "net.Dial connect call"))
	wantEscape := a1ResultExpectedFinding(source, "identity(known)", "net:*:*", "network handle escapes to an unclassified call")
	wantEscape.offset += len("identity(")
	a1ResultRequireFinding(t, got, wantEscape)
}
