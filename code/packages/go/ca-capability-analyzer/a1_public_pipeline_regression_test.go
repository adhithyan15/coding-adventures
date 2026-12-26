package main

import (
	"bytes"
	"context"
	"fmt"
	"os"
	"os/exec"
	"path/filepath"
	"reflect"
	"sort"
	"strings"
	"testing"
	"time"

	"github.com/adhithyan15/coding-adventures/code/packages/go/ca-capability-analyzer/tools/typeexports"
)

type a1PublicEventOracle struct {
	file       string
	line       int
	offset     int
	capability CapabilityString
	evidence   string
	ordinal    int
}

func a1PublicEventAt(file, source, marker string, line int, capability CapabilityString, evidence string, ordinal int) a1PublicEventOracle {
	offset := strings.Index(source, marker)
	if offset < 0 {
		panic("public event marker is absent from fixture source: " + marker)
	}
	return a1PublicEventOracle{file: file, line: line, offset: offset, capability: capability, evidence: evidence, ordinal: ordinal}
}

func a1PublicEventAtOffset(file string, line, offset int, capability CapabilityString, evidence string, ordinal int) a1PublicEventOracle {
	return a1PublicEventOracle{file: file, line: line, offset: offset, capability: capability, evidence: evidence, ordinal: ordinal}
}

func a1PublicLineAt(source, marker string) int {
	offset := strings.Index(source, marker)
	if offset < 0 {
		panic("public line marker is absent from fixture source: " + marker)
	}
	return 1 + strings.Count(source[:offset], "\n")
}

func a1PublicAssertDetectionLedger(t *testing.T, result AnalysisResult, want []a1PublicEventOracle) {
	t.Helper()
	got := a1PublicActualEventLedger(result)
	want = a1PublicOrderedEvents(want)
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("public source event ledger mismatch:\n got: %#v\nwant: %#v", got, want)
	}
}

func a1PublicActualEventLedger(result AnalysisResult) []a1PublicEventOracle {
	got := make([]a1PublicEventOracle, 0, len(result.Detected))
	for _, detection := range result.Detected {
		got = append(got, a1PublicEventOracle{
			file: detection.File, line: detection.Line, offset: detection.source.offset,
			capability: detection.Capability, evidence: detection.Evidence, ordinal: detection.orderOrdinal,
		})
	}
	return got
}

func a1PublicOrderedEvents(events []a1PublicEventOracle) []a1PublicEventOracle {
	ordered := append([]a1PublicEventOracle(nil), events...)
	sort.SliceStable(ordered, func(i, j int) bool {
		if ordered[i].file != ordered[j].file {
			return ordered[i].file < ordered[j].file
		}
		return ordered[i].offset < ordered[j].offset
	})
	return ordered
}

func a1PublicViolationMessages(events []a1PublicEventOracle) []string {
	messages := make([]string, 0, len(events))
	for _, event := range events {
		messages = append(messages, fmt.Sprintf("%s:%d: [CAP001] undeclared capability: %s (%s) — add to required_capabilities.json and regenerate gen_capabilities.go", event.file, event.line, event.capability, event.evidence))
	}
	return messages
}

func a1PublicAssertViolationLedger(t *testing.T, result AnalysisResult, want []a1PublicEventOracle) {
	t.Helper()
	got := make([]string, 0, len(result.Violations))
	for _, violation := range result.Violations {
		got = append(got, violation.Code+"\x00"+violation.Message)
	}
	want = a1PublicOrderedEvents(want)
	messages := a1PublicViolationMessages(want)
	expected := make([]string, len(messages))
	for index, message := range messages {
		expected[index] = "CAP001\x00" + message
	}
	if !reflect.DeepEqual(got, expected) {
		t.Fatalf("public violation ledger mismatch:\n got: %#v\nwant: %#v", got, expected)
	}
}

func a1PublicExpectedCLI(scope string, events []a1PublicEventOracle) string {
	return a1PublicExpectedCLIWithViolations(scope, events, events)
}

func a1PublicExpectedCLIWithViolations(scope string, events, violationEvents []a1PublicEventOracle) string {
	if len(events) == 0 {
		return ""
	}
	events = a1PublicOrderedEvents(events)
	violationEvents = a1PublicOrderedEvents(violationEvents)
	var out strings.Builder
	out.WriteString("Detected capabilities (" + scope + " scope):\n")
	for _, event := range events {
		fmt.Fprintf(&out, "  %s:%d: %s (%s)\n", event.file, event.line, event.capability, event.evidence)
	}
	for _, message := range a1PublicViolationMessages(violationEvents) {
		fmt.Fprintf(&out, "%s: %s\n", scope, message)
	}
	return out.String()
}

func a1PublicWriteManifests(t *testing.T, root string) {
	t.Helper()
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"Source-first public analyzer fixture."}`)
	writeFixture(t, root, testManifestName, `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"Source-first public test fixture."}`)
}

func a1PublicWriteNetworkGrants(t *testing.T, root string, targets ...string) {
	t.Helper()
	var entries []string
	for _, target := range targets {
		entries = append(entries, fmt.Sprintf(`{"category":"net","action":"connect","target":%q,"justification":"The fixture dials this fixed endpoint."}`, target))
	}
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[`+strings.Join(entries, ",")+`],"justification":"The fixture explicitly exercises fixed network endpoints."}`)
	writeFixture(t, root, testManifestName, `{"version":1,"package":"go/export-fixture","capabilities":[],"justification":"Source-first public test fixture."}`)
}

func a1PublicPrepareExports(t *testing.T, root string) string {
	t.Helper()
	bundle := filepath.Join(privateTestDir(t), "exports")
	if err := typeexports.Prepare(root, bundle, hostGoTool(), nil); err != nil {
		t.Fatalf("prepare source-bound offline exports: %v", err)
	}
	return bundle
}

func a1PublicBuildExecutable(t *testing.T) string {
	t.Helper()
	binary := filepath.Join(privateTestDir(t), hostExecutableName("ca-capability-analyzer"))
	ctx, cancel := context.WithTimeout(context.Background(), 2*time.Minute)
	defer cancel()
	command := exec.CommandContext(ctx, hostGoTool(), "build", "-o", binary, ".")
	command.Dir = filepath.Dir(mustSourceFilename(t))
	command.Env = append(os.Environ(), "GOTOOLCHAIN=local", "GOWORK=off", "GOFLAGS=")
	if output, err := command.CombinedOutput(); err != nil {
		t.Fatalf("build public analyzer executable: %v\n%s", err, output)
	}
	return binary
}

func a1PublicRunExecutable(t *testing.T, binary, root, bundle string) (int, string, string) {
	t.Helper()
	ctx, cancel := context.WithTimeout(context.Background(), 30*time.Second)
	defer cancel()
	command := exec.CommandContext(ctx, binary, "--dir", root, "--type-exports", bundle, "--verbose")
	command.Env = append(os.Environ(), "GOTOOLCHAIN=local", "GOWORK=off", "GOFLAGS=")
	var stdout, stderr bytes.Buffer
	command.Stdout, command.Stderr = &stdout, &stderr
	err := command.Run()
	return exitCode(err), stdout.String(), stderr.String()
}

func TestA1PublicMutualSCCKeepsCycleCoarseAndAcyclicPathPrecise(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	source := `package fixture
import "net"
func cycleA() {
    conn, _ := net.Dial("tcp", "192.0.2.51:4051")
    cycleB(conn)
}
func cycleB(conn net.Conn) { cycleC(conn) }
func cycleC(conn net.Conn) {
    cycleA()
    _ = conn.Close()
}
func acyclic(conn net.Conn) { _ = conn.Close() }
func caller() {
    conn, _ := net.Dial("tcp", "198.51.100.51:4051")
    acyclic(conn)
}
`
	writeFixture(t, root, "client.go", source)
	a1PublicWriteManifests(t, root)
	bundle := a1PublicPrepareExports(t, root)
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatalf("analyze real SCC fixture: %v", err)
	}
	want := []a1PublicEventOracle{
		a1PublicEventAt("client.go", source, `net.Dial("tcp", "192.0.2.51:4051")`, 4, "net:connect:192.0.2.51:4051", "net.Dial connect call", 0),
		a1PublicEventAtOffset("client.go", 5, strings.Index(source, "cycleB(conn)")+len("cycleB("), "net:*:*", "network handle escapes to an unclassified call", 0),
		a1PublicEventAtOffset("client.go", 7, strings.Index(source, "cycleC(conn)")+len("cycleC("), "net:*:*", "network handle escapes to an unclassified call", 0),
		a1PublicEventAt("client.go", source, "conn.Close()", 10, "net:*:*", "network handle has unresolved origin or operation", 0),
		a1PublicEventAt("client.go", source, "conn.Close()", 10, "net:*:*", "unclassified net operation", 0),
		a1PublicEventAt("client.go", source, `net.Dial("tcp", "198.51.100.51:4051")`, 14, "net:connect:198.51.100.51:4051", "net.Dial connect call", 0),
	}
	a1PublicAssertDetectionLedger(t, result.Production, want)
	a1PublicAssertViolationLedger(t, result.Production, want)
	if len(result.Production.Errors) != 0 || len(result.Tests.Errors) != 0 {
		t.Fatalf("SCC refusal must remain a conservative fallback without a budget/type error: production=%v tests=%v", result.Production.Errors, result.Tests.Errors)
	}
	var stdout, stderr bytes.Buffer
	if code := runWithTypeExports(root, bundle, true, &stdout, &stderr); code != 1 {
		t.Fatalf("undeclared cycle/acyclic findings should exit 1, got %d: stdout=%q stderr=%q", code, stdout.String(), stderr.String())
	}
	if got, expected := stdout.String(), a1PublicExpectedCLI("production", want); got != expected {
		t.Fatalf("public SCC CLI ledger mismatch:\n got: %q\nwant: %q", got, expected)
	}
	if stderr.Len() != 0 {
		t.Fatalf("unexpected SCC CLI diagnostics: %q", stderr.String())
	}

	// Exact endpoint grants cover the acquisitions but cannot authorize the
	// deliberately coarse SCC events. The SCC remains a precision fallback and
	// adds no analysis error; the independent acyclic helper also remains refined.
	a1PublicWriteNetworkGrants(t, root, "192.0.2.51:4051", "198.51.100.51:4051")
	grantedBundle := a1PublicPrepareExports(t, root)
	granted, err := AnalyzeScopesWithTypeExports(root, grantedBundle)
	if err != nil {
		t.Fatalf("analyze granted SCC fixture: %v", err)
	}
	a1PublicAssertDetectionLedger(t, granted.Production, want)
	coarseWant := make([]a1PublicEventOracle, 0, len(want))
	for _, event := range want {
		if event.capability == "net:*:*" {
			coarseWant = append(coarseWant, event)
		}
	}
	a1PublicAssertViolationLedger(t, granted.Production, coarseWant)
	if len(granted.Production.Errors) != 0 || len(granted.Tests.Errors) != 0 {
		t.Fatalf("endpoint grants must not turn SCC fallback into an analysis error: production=%+v tests=%+v", granted.Production, granted.Tests)
	}
	var grantedOut, grantedErr bytes.Buffer
	if code := runWithTypeExports(root, grantedBundle, true, &grantedOut, &grantedErr); code != 1 {
		t.Fatalf("endpoint-granted SCC with coarse findings CLI exit=%d, want 1; stdout=%q stderr=%q", code, grantedOut.String(), grantedErr.String())
	}
	if grantedOut.String() != a1PublicExpectedCLIWithViolations("production", want, coarseWant) || grantedErr.Len() != 0 {
		t.Fatalf("endpoint-granted SCC CLI ledger mismatch: stdout=%q stderr=%q", grantedOut.String(), grantedErr.String())
	}
}

func TestA1PublicTupleAssignableActualsKeepDeclaredResultOrdinals(t *testing.T) {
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
func tuple() (int, concreteConn, net.Conn) { return 0, concreteConn{}, nil }
func sink(code int, concrete net.Conn, nilHandle net.Conn) { _ = concrete.Close(); _ = nilHandle.Close() }
func caller() { sink(tuple()) }
`
	writeFixture(t, root, "client.go", source)
	a1PublicWriteManifests(t, root)
	bundle := a1PublicPrepareExports(t, root)
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatalf("analyze tuple assignability fixture: %v", err)
	}
	want := []a1PublicEventOracle{
		a1PublicEventAt("client.go", source, "tuple())", a1PublicLineAt(source, "tuple())"), "net:*:*", "tuple result ordinal 1 passed as a network handle remains coarse", 1),
		a1PublicEventAt("client.go", source, "tuple())", a1PublicLineAt(source, "tuple())"), "net:*:*", "tuple result ordinal 2 passed as a network handle remains coarse", 2),
		a1PublicEventAt("client.go", source, "concrete.Close()", a1PublicLineAt(source, "concrete.Close()"), "net:*:*", "network handle has unresolved origin or operation", 0),
		a1PublicEventAt("client.go", source, "concrete.Close()", a1PublicLineAt(source, "concrete.Close()"), "net:*:*", "unclassified net operation", 0),
		a1PublicEventAt("client.go", source, "nilHandle.Close()", a1PublicLineAt(source, "nilHandle.Close()"), "net:*:*", "network handle has unresolved origin or operation", 0),
		a1PublicEventAt("client.go", source, "nilHandle.Close()", a1PublicLineAt(source, "nilHandle.Close()"), "net:*:*", "unclassified net operation", 0),
	}
	a1PublicAssertDetectionLedger(t, result.Production, want)
	a1PublicAssertViolationLedger(t, result.Production, want)
	if len(result.Production.Errors) != 0 {
		t.Fatalf("assignable concrete and tuple nil slots are conservative findings, not type errors: %v", result.Production.Errors)
	}
	var stdout, stderr bytes.Buffer
	if code := runWithTypeExports(root, bundle, true, &stdout, &stderr); code != 1 {
		t.Fatalf("two undeclared tuple-slot findings should exit 1, got %d: stdout=%q stderr=%q", code, stdout.String(), stderr.String())
	}
	if got, expected := stdout.String(), a1PublicExpectedCLI("production", want); got != expected {
		t.Fatalf("public tuple CLI ledger mismatch:\n got: %q\nwant: %q", got, expected)
	}
	if stderr.Len() != 0 {
		t.Fatalf("unexpected tuple CLI diagnostics: %q", stderr.String())
	}
}

func TestA1PublicKnownAndUnknownJoinIsInvariantToFileOrder(t *testing.T) {
	helperSource := `package fixture
import "net"
var unknownConn net.Conn
func identity(conn net.Conn) net.Conn { return conn }
func inner(conn net.Conn) { _ = conn.Close() }
func outer(conn net.Conn) { alias := identity(conn); inner(alias) }
`
	knownSource := `package fixture
import "net"
func knownCaller() { conn, _ := net.Dial("tcp", "192.0.2.61:4061"); outer(conn) }
`
	mixedSource := `package fixture
import "net"
func mixedCaller() { conn, _ := net.Dial("tcp", "198.51.100.61:4061"); alias := conn; alias = unknownConn; outer(alias) }
`
	type fileOrder struct{ known, mixed string }
	orders := []fileOrder{{known: "a_known.go", mixed: "z_mixed.go"}, {known: "z_known.go", mixed: "a_mixed.go"}}
	var firstNormalized []a1PublicEventOracle
	for index, order := range orders {
		root := physicalTestDir(t)
		writeExportFixture(t, root)
		writeFixture(t, root, "helpers.go", helperSource)
		writeFixture(t, root, order.known, knownSource)
		writeFixture(t, root, order.mixed, mixedSource)
		a1PublicWriteManifests(t, root)
		bundle := a1PublicPrepareExports(t, root)
		result, err := AnalyzeScopesWithTypeExports(root, bundle)
		if err != nil {
			t.Fatalf("file order %d public analysis: %v", index, err)
		}
		want := []a1PublicEventOracle{
			a1PublicEventAtOffset("helpers.go", 6, strings.Index(helperSource, "identity(conn)")+len("identity("), "net:*:*", "network handle escapes to an unclassified call", 0),
			a1PublicEventAtOffset("helpers.go", 6, strings.Index(helperSource, "inner(alias)")+len("inner("), "net:*:*", "network handle escapes to an unclassified call", 0),
			a1PublicEventAt("helpers.go", helperSource, "conn.Close()", 5, "net:*:*", "network handle has unresolved origin or operation", 0),
			a1PublicEventAt("helpers.go", helperSource, "conn.Close()", 5, "net:*:*", "unclassified net operation", 0),
			a1PublicEventAt(order.known, knownSource, `net.Dial("tcp", "192.0.2.61:4061")`, 3, "net:connect:192.0.2.61:4061", "net.Dial connect call", 0),
			a1PublicEventAtOffset(order.known, 3, strings.Index(knownSource, "outer(conn)")+len("outer("), "net:*:*", "network handle escapes to an unclassified call", 0),
			a1PublicEventAt(order.mixed, mixedSource, `net.Dial("tcp", "198.51.100.61:4061")`, 3, "net:connect:198.51.100.61:4061", "net.Dial connect call", 0),
			a1PublicEventAtOffset(order.mixed, 3, strings.Index(mixedSource, "outer(alias)")+len("outer("), "net:*:*", "network handle escapes to an unclassified call", 0),
		}
		a1PublicAssertDetectionLedger(t, result.Production, want)
		a1PublicAssertViolationLedger(t, result.Production, want)
		var stdout, stderr bytes.Buffer
		if code := runWithTypeExports(root, bundle, true, &stdout, &stderr); code != 1 {
			t.Fatalf("file order %d mixed known/unknown flow exit=%d, want 1: stdout=%q stderr=%q", index, code, stdout.String(), stderr.String())
		}
		if got, expected := stdout.String(), a1PublicExpectedCLI("production", want); got != expected {
			t.Fatalf("file order %d complete CLI ledger differs:\n got: %q\nwant: %q", index, got, expected)
		}
		if stderr.Len() != 0 {
			t.Fatalf("file order %d unexpected diagnostics: %q", index, stderr.String())
		}
		normalize := func(events []a1PublicEventOracle) []a1PublicEventOracle {
			normalized := append([]a1PublicEventOracle(nil), events...)
			for eventIndex := range normalized {
				event := &normalized[eventIndex]
				if event.file == order.known {
					event.file = "known.go"
				} else if event.file == order.mixed {
					event.file = "mixed.go"
				}
			}
			return a1PublicOrderedEvents(normalized)
		}
		normalized := normalize(a1PublicActualEventLedger(result.Production))
		if index == 0 {
			firstNormalized = normalized
		} else if !reflect.DeepEqual(normalized, firstNormalized) {
			t.Fatalf("analyzer's actual known/unknown event ledger changed under file-order permutation:\n first: %#v\n second: %#v", firstNormalized, normalized)
		}
	}

	// A known-only control proves that the coarse events above are caused by
	// the unknown alternative, rather than by the shared helper declarations.
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "helpers.go", helperSource)
	writeFixture(t, root, "known.go", knownSource)
	a1PublicWriteManifests(t, root)
	bundle := a1PublicPrepareExports(t, root)
	knownOnly, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatalf("known-only public control: %v", err)
	}
	knownWant := []a1PublicEventOracle{a1PublicEventAt("known.go", knownSource, `net.Dial("tcp", "192.0.2.61:4061")`, 3, "net:connect:192.0.2.61:4061", "net.Dial connect call", 0)}
	a1PublicAssertDetectionLedger(t, knownOnly.Production, knownWant)
	if len(knownOnly.Production.Errors) != 0 {
		t.Fatalf("known-only control unexpectedly refused precision: %v", knownOnly.Production.Errors)
	}
	a1PublicWriteNetworkGrants(t, root, "192.0.2.61:4061")
	knownBundle := a1PublicPrepareExports(t, root)
	var knownOut, knownErr bytes.Buffer
	if code := runWithTypeExports(root, knownBundle, true, &knownOut, &knownErr); code != 0 {
		t.Fatalf("independent exact-host-grant control exit=%d, want 0: stdout=%q stderr=%q", code, knownOut.String(), knownErr.String())
	}
	wantKnownOut := a1PublicExpectedCLIWithViolations("production", knownWant, nil) + fmt.Sprintf("ca-capability-analyzer: %s passed (production and tests)\n", knownOnly.Dir)
	if knownOut.String() != wantKnownOut || knownErr.Len() != 0 {
		t.Fatalf("independent exact-host-grant CLI ledger differs: stdout=%q stderr=%q want=%q", knownOut.String(), knownErr.String(), wantKnownOut)
	}
}

func TestA1PublicJoinedInventoryIncludesValueOnlyWithoutInventingCall(t *testing.T) {
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	production := `package fixture
import "net"
func privateHelper(conn net.Conn) {}
var _ = privateHelper
func productionUse() { conn, _ := net.Dial("tcp", "192.0.2.91:4091"); _ = conn.Close() }
`
	internal := `package fixture
import (
    "net"
    "testing"
)
func TestValueOnly(t *testing.T) { _ = privateHelper; conn, _ := net.Dial("tcp", "198.51.100.91:4091"); _ = conn.Close() }
`
	external := `package fixture_test
import (
    "net"
    "testing"
)
func externalHelper(conn net.Conn) {}
func TestExternalValueOnly(t *testing.T) { _ = externalHelper; conn, _ := net.Dial("tcp", "203.0.113.91:4091"); _ = conn.Close() }
`
	writeFixture(t, root, "client.go", production)
	writeFixture(t, root, "client_test.go", internal)
	writeFixture(t, root, "external_test.go", external)
	a1PublicWriteManifests(t, root)
	bundle := a1PublicPrepareExports(t, root)
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatalf("analyze joined inventory value-only fixture: %v", err)
	}
	prodWant := []a1PublicEventOracle{
		a1PublicEventAt("client.go", production, "privateHelper\nfunc productionUse", a1PublicLineAt(production, "privateHelper\nfunc productionUse"), "net:*:*", "private network helper function value remains coarse", 0),
		a1PublicEventAt("client.go", production, `net.Dial("tcp", "192.0.2.91:4091")`, a1PublicLineAt(production, `net.Dial("tcp", "192.0.2.91:4091")`), "net:connect:192.0.2.91:4091", "net.Dial connect call", 0),
	}
	testWant := []a1PublicEventOracle{
		a1PublicEventAt("client_test.go", internal, "privateHelper", a1PublicLineAt(internal, "privateHelper"), "net:*:*", "production-private helper function value from internal tests remains coarse", 0),
		a1PublicEventAt("client_test.go", internal, `net.Dial("tcp", "198.51.100.91:4091")`, a1PublicLineAt(internal, `net.Dial("tcp", "198.51.100.91:4091")`), "net:connect:198.51.100.91:4091", "net.Dial connect call", 0),
		a1PublicEventAt("external_test.go", external, "externalHelper;", a1PublicLineAt(external, "externalHelper;"), "net:*:*", "private network helper function value remains coarse", 0),
		a1PublicEventAt("external_test.go", external, `net.Dial("tcp", "203.0.113.91:4091")`, a1PublicLineAt(external, `net.Dial("tcp", "203.0.113.91:4091")`), "net:connect:203.0.113.91:4091", "net.Dial connect call", 0),
	}
	a1PublicAssertDetectionLedger(t, result.Production, prodWant)
	a1PublicAssertDetectionLedger(t, result.Tests, testWant)
	a1PublicAssertViolationLedger(t, result.Production, prodWant)
	a1PublicAssertViolationLedger(t, result.Tests, testWant)
	if len(result.Production.Errors) != 0 || len(result.Tests.Errors) != 0 {
		t.Fatalf("complete joined inventory must not fail closed: production=%v tests=%v", result.Production.Errors, result.Tests.Errors)
	}
	var stdout, stderr bytes.Buffer
	if code := runWithTypeExports(root, bundle, true, &stdout, &stderr); code != 1 {
		t.Fatalf("joined value-only undeclared findings exit=%d, want 1: stdout=%q stderr=%q", code, stdout.String(), stderr.String())
	}
	wantCLI := a1PublicExpectedCLI("production", prodWant) + a1PublicExpectedCLI("tests", testWant)
	if stdout.String() != wantCLI || stderr.Len() != 0 {
		t.Fatalf("joined value-only CLI event ledger differs:\n got stdout=%q stderr=%q\nwant stdout=%q", stdout.String(), stderr.String(), wantCLI)
	}
}

func TestA1PublicIncompleteIntakePreservesNativeDetectionLedgers(t *testing.T) {
	binary := a1PublicBuildExecutable(t)
	for _, mode := range []string{"external-parse", "internal-parse", "production-type"} {
		if !t.Run(mode, func(t *testing.T) {
			root := physicalTestDir(t)
			writeExportFixture(t, root)
			production := `package fixture
import (
    "net"
    "os"
)
func Sentinel() {}
func consumeProduction(conn net.Conn) { _ = conn.Close() }
func productionRead() { conn, _ := net.Dial("tcp", "192.0.2.81:4081"); consumeProduction(conn); _, _ = os.ReadFile("production") }
`
			internal := `package fixture
import (
    "os"
    "testing"
)
func TestInternalRead(t *testing.T) { _, _ = os.ReadFile("internal") }
`
			external := fmt.Sprintf(`package fixture_test
import (
    "os"
    "testing"
    fixture %q
)
func TestExternalRead(t *testing.T) { fixture.Sentinel(); _, _ = os.ReadFile("external") }
`, exportTestModule)
			writeFixture(t, root, "client.go", production)
			writeFixture(t, root, "internal_test.go", internal)
			writeFixture(t, root, "external_test.go", external)
			a1PublicWriteManifests(t, root)
			bundle := a1PublicPrepareExports(t, root)
			clean, err := AnalyzeScopesWithTypeExports(root, bundle)
			if err != nil {
				t.Fatalf("clean paired intake control: %v", err)
			}
			cleanProdWant := []a1PublicEventOracle{
				a1PublicEventAt("client.go", production, `net.Dial("tcp", "192.0.2.81:4081")`, a1PublicLineAt(production, `net.Dial("tcp", "192.0.2.81:4081")`), "net:connect:192.0.2.81:4081", "net.Dial connect call", 0),
				a1PublicEventAt("client.go", production, `os.ReadFile("production")`, a1PublicLineAt(production, `os.ReadFile("production")`), "fs:read:*", "os.ReadFile call", 0),
			}
			cleanTestWant := []a1PublicEventOracle{
				a1PublicEventAt("external_test.go", external, `os.ReadFile("external")`, 7, "fs:read:*", "os.ReadFile call", 0),
				a1PublicEventAt("internal_test.go", internal, `os.ReadFile("internal")`, 6, "fs:read:*", "os.ReadFile call", 0),
			}
			a1PublicAssertDetectionLedger(t, clean.Production, cleanProdWant)
			a1PublicAssertDetectionLedger(t, clean.Tests, cleanTestWant)
			if len(clean.Production.Errors) != 0 || len(clean.Production.ParseErrors) != 0 || len(clean.Tests.Errors) != 0 || len(clean.Tests.ParseErrors) != 0 {
				t.Fatalf("clean paired intake control unexpectedly incomplete: production=%+v tests=%+v", clean.Production, clean.Tests)
			}
			if mode == "production-type" {
				production = `package fixture
import (
    "net"
    "os"
)
var invalid int = "wrong"
func Sentinel() {}
func consumeProduction(conn net.Conn) { _ = conn.Close() }
func productionRead() { conn, _ := net.Dial("tcp", "192.0.2.81:4081"); consumeProduction(conn); _, _ = os.ReadFile("production") }
`
				writeFixture(t, root, "client.go", production)
				bundle = a1PublicPrepareExports(t, root)
			}
			if mode == "external-parse" {
				writeFixture(t, root, "broken_external_test.go", "package fixture_test\nfunc Broken( {\n")
			} else if mode == "internal-parse" {
				writeFixture(t, root, "broken_internal_test.go", "package fixture\nfunc Broken( {\n")
			}
			result, err := AnalyzeScopesWithTypeExports(root, bundle)
			if err != nil {
				t.Fatalf("incomplete source should return a scoped result: %v", err)
			}
			prodWant := []a1PublicEventOracle{
				a1PublicEventAt("client.go", production, `os.ReadFile("production")`, a1PublicLineAt(production, `os.ReadFile("production")`), "fs:read:*", "os.ReadFile call", 0),
			}
			if mode == "production-type" {
				prodWant = []a1PublicEventOracle{
					a1PublicEventAt("client.go", production, `"net"`, a1PublicLineAt(production, `"net"`), "net:*:*", "unresolved net operation requires offline type exports", 0),
					prodWant[0],
				}
			} else {
				prodWant = append(prodWant,
					a1PublicEventAtOffset("client.go", a1PublicLineAt(production, "consumeProduction(conn)"), strings.Index(production, "consumeProduction(conn)")+len("consumeProduction("), "net:*:*", "network handle escapes to an unclassified call", 0),
					a1PublicEventAt("client.go", production, "conn.Close()", a1PublicLineAt(production, "conn.Close()"), "net:*:*", "network handle has unresolved origin or operation", 0),
					a1PublicEventAt("client.go", production, "conn.Close()", a1PublicLineAt(production, "conn.Close()"), "net:*:*", "unclassified net operation", 0),
					a1PublicEventAt("client.go", production, `net.Dial("tcp", "192.0.2.81:4081")`, a1PublicLineAt(production, `net.Dial("tcp", "192.0.2.81:4081")`), "net:connect:192.0.2.81:4081", "net.Dial connect call", 0),
				)
			}
			testWant := []a1PublicEventOracle{
				a1PublicEventAt("external_test.go", external, `os.ReadFile("external")`, 7, "fs:read:*", "os.ReadFile call", 0),
				a1PublicEventAt("internal_test.go", internal, `os.ReadFile("internal")`, 6, "fs:read:*", "os.ReadFile call", 0),
			}
			a1PublicAssertDetectionLedger(t, result.Production, prodWant)
			a1PublicAssertDetectionLedger(t, result.Tests, testWant)
			a1PublicAssertViolationLedger(t, result.Production, prodWant)
			a1PublicAssertViolationLedger(t, result.Tests, testWant)
			if mode == "production-type" {
				const typeMessage = `cannot use "wrong" (untyped string constant) as int value in variable declaration`
				wantTypeError := filepath.Join(root, "client.go") + ":6:19: " + typeMessage
				wantShared := "internal test type context is incomplete; private helper inventory cannot be proven complete"
				wantProductionErrors := []string{wantTypeError, wantShared}
				wantTestTypeFailure := "production type resolution failed; test package cannot be checked"
				wantTestErrors := []string{wantTypeError, wantTestTypeFailure, wantTestTypeFailure, wantShared}
				if !reflect.DeepEqual(result.Production.Errors, wantProductionErrors) || !reflect.DeepEqual(result.Tests.Errors, wantTestErrors) || len(result.Production.ParseErrors) != 0 || len(result.Tests.ParseErrors) != 0 {
					t.Fatalf("complete production type-resolution ledger differs: production errors=%q parse=%q; tests errors=%q parse=%q", result.Production.Errors, result.Production.ParseErrors, result.Tests.Errors, result.Tests.ParseErrors)
				}
			} else {
				brokenName := "broken_" + strings.TrimSuffix(mode, "-parse") + "_test.go"
				wantParse := fmt.Sprintf("%s: parse error: %s:2:14: expected ')', found '{' (and 3 more errors)", brokenName, filepath.Join(root, brokenName))
				if !reflect.DeepEqual(result.Tests.ParseErrors, []string{wantParse}) {
					t.Fatalf("wrong complete parse-error ledger for %s: got=%q want=%q", mode, result.Tests.ParseErrors, []string{wantParse})
				}
				wantShared := "internal test source inventory is incomplete; private helper precision is disabled"
				wantProdErrors := []string{"production helper-use inventory is incomplete; helper precision is disabled", wantShared}
				wantTestErrors := []string{
					"test source inventory is incomplete; helper precision is disabled",
					"test source inventory is incomplete; helper precision is disabled",
					wantShared,
				}
				if !reflect.DeepEqual(result.Production.Errors, wantProdErrors) || !reflect.DeepEqual(result.Tests.Errors, wantTestErrors) {
					t.Fatalf("complete intake error ledger differs for %s: production=%q tests=%q", mode, result.Production.Errors, result.Tests.Errors)
				}
			}
			if result.Production.Passed() || result.Tests.Passed() {
				t.Fatalf("incomplete intake must not pass: production=%+v tests=%+v", result.Production, result.Tests)
			}
			var stdout, stderr bytes.Buffer
			code := runWithTypeExports(root, bundle, true, &stdout, &stderr)
			expectedCode := 2
			if code != expectedCode {
				t.Fatalf("%s CLI exit=%d want %d; stdout=%q stderr=%q", mode, code, expectedCode, stdout.String(), stderr.String())
			}
			wantCLI := a1PublicExpectedCLI("production", prodWant) + a1PublicExpectedCLI("tests", testWant)
			if stdout.String() != wantCLI {
				t.Fatalf("%s CLI retained-event/violation ledger mismatch:\n got: %q\nwant: %q", mode, stdout.String(), wantCLI)
			}
			if mode != "production-type" {
				var expectedStderr strings.Builder
				fmt.Fprintf(&expectedStderr, "ca-capability-analyzer: production: %s\n", result.Production.Errors[0])
				fmt.Fprintf(&expectedStderr, "ca-capability-analyzer: production: %s\n", result.Production.Errors[1])
				fmt.Fprintf(&expectedStderr, "ca-capability-analyzer: tests warning: %s\n", result.Tests.ParseErrors[0])
				for _, message := range result.Tests.Errors {
					fmt.Fprintf(&expectedStderr, "ca-capability-analyzer: tests: %s\n", message)
				}
				if stderr.String() != expectedStderr.String() {
					t.Fatalf("%s CLI complete intake diagnostics differ:\n got: %q\nwant: %q", mode, stderr.String(), expectedStderr.String())
				}
			} else {
				var expectedStderr strings.Builder
				for _, message := range result.Production.Errors {
					fmt.Fprintf(&expectedStderr, "ca-capability-analyzer: production: %s\n", message)
				}
				for _, message := range result.Tests.Errors {
					fmt.Fprintf(&expectedStderr, "ca-capability-analyzer: tests: %s\n", message)
				}
				if stderr.String() != expectedStderr.String() {
					t.Fatalf("production type CLI complete diagnostics differ:\n got: %q\nwant: %q", stderr.String(), expectedStderr.String())
				}
			}
			binaryCode, binaryOut, binaryErr := a1PublicRunExecutable(t, binary, root, bundle)
			if binaryCode != expectedCode || binaryOut != wantCLI || binaryErr != stderr.String() {
				t.Fatalf("normal executable result differs from the CLI-core oracle: exit=%d stdout=%q stderr=%q; want exit=%d stdout=%q stderr=%q", binaryCode, binaryOut, binaryErr, expectedCode, wantCLI, stderr.String())
			}
		}) {
			return
		}
	}
}
