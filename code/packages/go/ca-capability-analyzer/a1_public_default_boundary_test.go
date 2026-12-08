package main

import (
	"fmt"
	"go/ast"
	"go/parser"
	"go/token"
	"reflect"
	"strings"
	"testing"
)

const a1GateBTarget = "192.0.2.1:80"
const a1GateBTestTarget = "192.0.2.4:83"

func a1GateBExternalControl() string {
	return "package fixture_test\nimport \"net\"\nfunc independent(conn net.Conn) { _ = conn.Close() }\nfunc testControl() { c, _ := net.Dial(\"tcp\", \"" + a1GateBTestTarget + "\"); independent(c) }\n"
}

func a1GateBWriteManifests(t *testing.T, root string) {
	t.Helper()
	writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"`+a1GateBTarget+`","justification":"Production boundary fixture acquisition."}],"justification":"Default boundary fixture."}`)
	writeFixture(t, root, testManifestName, `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"`+a1GateBTestTarget+`","justification":"Independent tests-owner control acquisition."}],"justification":"Default boundary fixture."}`)
}

type a1GateBFixture struct {
	source       string
	refusal      bool
	refusalFile  string
	refusalAt    int
	refusalCount int
	limit        int
	counter      string
	coarseClose  bool
	coarseCalls  bool
	valueRefs    bool
}

func a1GateBHeader() string {
	return "package fixture\nimport \"net\"\n"
}

func a1GateBDial() string {
	return "func production() { c, _ := net.Dial(\"tcp\", \"" + a1GateBTarget + "\"); sink(c) }\n"
}

func a1GateBOneSink(count int) a1GateBFixture {
	var source strings.Builder
	source.WriteString(a1GateBHeader())
	source.WriteString("func sink(conn net.Conn) { _ = conn.Close() }\n")
	source.WriteString("func production() { c, _ := net.Dial(\"tcp\", \"" + a1GateBTarget + "\"); ")
	for index := 0; index < count; index++ {
		source.WriteString("sink(c); ")
	}
	source.WriteString("}\n")
	fixture := a1GateBFixture{source: source.String(), coarseCalls: true, coarseClose: true}
	return fixture
}

func a1GateBBodies(count int) a1GateBFixture {
	var source strings.Builder
	source.WriteString(a1GateBHeader())
	for index := 0; index < count; index++ {
		source.WriteString(fmt.Sprintf("func sink%03d(conn net.Conn) { _ = conn.Close() }\n", index))
	}
	source.WriteString("func production() { c, _ := net.Dial(\"tcp\", \"" + a1GateBTarget + "\"); ")
	for index := 0; index < count; index++ {
		source.WriteString(fmt.Sprintf("sink%03d(c); ", index))
	}
	source.WriteString("}\n")
	return a1GateBFixture{
		source: source.String(), counter: "entered reachable bodies", limit: 128,
		refusal: count == 129, refusalCount: count,
		coarseClose: count == 129, coarseCalls: count == 129,
	}
}

func a1GateBInventory(count int) a1GateBFixture {
	var source strings.Builder
	source.WriteString(a1GateBHeader())
	source.WriteString("func sink(conn net.Conn) {}\n")
	for index := 0; index < count; index++ {
		source.WriteString(fmt.Sprintf("var value%04d = sink\n", index))
	}
	source.WriteString("func production() { _, _ = net.Dial(\"tcp\", \"" + a1GateBTarget + "\") }\n")
	return a1GateBFixture{source: source.String(), counter: "inventory references", limit: 4096, valueRefs: true, refusal: count == 4097, refusalCount: count}
}

func a1GateBTrackedUses(count int) a1GateBFixture {
	var source strings.Builder
	source.WriteString(a1GateBHeader())
	source.WriteString("func sink(conn net.Conn) {\n")
	for index := 0; index < count; index++ {
		source.WriteString("_ = conn.Close();\n")
	}
	source.WriteString("}\nfunc production() { c, _ := net.Dial(\"tcp\", \"" + a1GateBTarget + "\"); sink(c) }\n")
	return a1GateBFixture{source: source.String(), counter: "tracked object uses", limit: 4096, refusal: count == 4097, refusalCount: count, coarseClose: count == 4097, coarseCalls: count == 4097}
}

func a1GateBSlots(locals int) a1GateBFixture {
	var source strings.Builder
	source.WriteString(a1GateBHeader())
	source.WriteString("func sink(conn net.Conn) {\n")
	for index := 0; index < locals; index++ {
		source.WriteString(fmt.Sprintf("var local%02d net.Conn\n_ = local%02d\n", index, index))
	}
	source.WriteString("_ = conn.Close()\n}\nfunc production() { c, _ := net.Dial(\"tcp\", \"" + a1GateBTarget + "\"); sink(c) }\n")
	return a1GateBFixture{source: source.String(), counter: "tracked slots per body", limit: 32, refusal: locals == 32, refusalCount: locals + 1, coarseClose: locals == 32, coarseCalls: locals == 32}
}

func a1GateBHops(hops int) a1GateBFixture {
	var source strings.Builder
	source.WriteString(a1GateBHeader())
	for index := 0; index < hops; index++ {
		if index == hops-1 {
			source.WriteString(fmt.Sprintf("func hop%02d(conn net.Conn) { _ = conn.Close() }\n", index))
		} else {
			source.WriteString(fmt.Sprintf("func hop%02d(conn net.Conn) { hop%02d(conn) }\n", index, index+1))
		}
	}
	source.WriteString("func production() { c, _ := net.Dial(\"tcp\", \"" + a1GateBTarget + "\"); hop00(c) }\n")
	return a1GateBFixture{source: source.String(), counter: "forwarding hops", limit: 8, refusal: hops == 9, refusalCount: hops, coarseClose: hops == 9, coarseCalls: hops == 9}
}

func a1GateBWork(emptyStatements int) a1GateBFixture {
	const prefix = "package fixture\nimport \"net\"\nfunc caller() {\n    c, _ := net.Dial(\"tcp\", \"192.0.2.1:80\")\n    sink(c)\n}\nfunc sink(c net.Conn) {"
	source := prefix + strings.Repeat(";", emptyStatements) + "}\n"
	fixture := a1GateBFixture{source: source, counter: "transfer work", limit: 65536, refusal: emptyStatements == 65533, refusalCount: 65537, coarseCalls: emptyStatements == 65533}
	if fixture.refusal {
		fixture.refusalFile = "client.go"
		fixture.refusalAt = 65658
	}
	return fixture
}

func a1GateBCheckWorkSource(t *testing.T, source string, wantEmpty int) {
	t.Helper()
	fset := token.NewFileSet()
	file, err := parser.ParseFile(fset, "client.go", source, parser.AllErrors)
	if err != nil {
		t.Fatalf("work fixture must parse: %v", err)
	}
	var sink *ast.FuncDecl
	for _, declaration := range file.Decls {
		if function, ok := declaration.(*ast.FuncDecl); ok && function.Name.Name == "sink" {
			sink = function
		}
	}
	if sink == nil {
		t.Fatal("work fixture has no sink body")
	}
	count := 0
	for _, statement := range sink.Body.List {
		empty, ok := statement.(*ast.EmptyStmt)
		if !ok || empty.Implicit {
			t.Fatalf("sink body contains non-explicit statement: %T %+v", statement, statement)
		}
		count++
	}
	if count != wantEmpty || len(sink.Body.List) != wantEmpty {
		t.Fatalf("independent work AST count=%d statements=%d want %d explicit EmptyStmts", count, len(sink.Body.List), wantEmpty)
	}
}

func a1GateBEvent(file string, source string, offset int, capability CapabilityString, evidence string) a1PublicEventOracle {
	return a1PublicEventAtOffset(file, 1+strings.Count(source[:offset], "\n"), offset, capability, evidence, 0)
}

func a1GateBOffsets(source, marker string) []int {
	var offsets []int
	for start := 0; ; {
		relative := strings.Index(source[start:], marker)
		if relative < 0 {
			return offsets
		}
		at := start + relative
		offsets = append(offsets, at)
		start = at + len(marker)
	}
}

func a1GateBExpected(fixture a1GateBFixture, failed bool) ([]a1PublicEventOracle, []a1PublicEventOracle, []string) {
	source := fixture.source
	var detections, violationEvents []a1PublicEventOracle
	dial := strings.Index(source, "net.Dial(")
	detections = append(detections, a1GateBEvent("client.go", source, dial, "net:connect:"+a1GateBTarget, "net.Dial connect call"))
	for _, offset := range a1GateBOffsets(source, "= sink") {
		if !fixture.valueRefs {
			continue
		}
		at := offset + 2
		event := a1GateBEvent("client.go", source, at, "net:*:*", "private network helper function value remains coarse")
		detections = append(detections, event)
		violationEvents = append(violationEvents, event)
	}
	if failed && fixture.coarseCalls {
		for _, offset := range a1GateBCallArgumentOffsets(source) {
			event := a1GateBEvent("client.go", source, offset, "net:*:*", "network handle escapes to an unclassified call")
			detections = append(detections, event)
			violationEvents = append(violationEvents, event)
		}
	}
	if failed && fixture.coarseClose {
		for _, offset := range a1GateBOffsets(source, "conn.Close()") {
			detections = append(detections,
				a1GateBEvent("client.go", source, offset, "net:*:*", "network handle has unresolved origin or operation"),
				a1GateBEvent("client.go", source, offset, "net:*:*", "unclassified net operation"),
			)
			violationEvents = append(violationEvents,
				a1GateBEvent("client.go", source, offset, "net:*:*", "network handle has unresolved origin or operation"),
				a1GateBEvent("client.go", source, offset, "net:*:*", "unclassified net operation"),
			)
		}
	}
	detections = a1GateBSortEvents(detections)
	violationEvents = a1GateBSortEvents(violationEvents)
	errors := []string{}
	if failed {
		offset := a1GateBRefusalOffset(fixture)
		file := fixture.refusalFile
		if file == "" {
			file = "client.go"
		}
		counter := fixture.counter
		localLimitFailure := counter == "tracked slots per body" || counter == "forwarding hops"
		if counter == "tracked slots per body" {
			offset = strings.Index(source, "func sink") + len("func ")
		} else if counter == "forwarding hops" {
			offset = strings.Index(source, "func hop00") + len("func ")
		} else if counter == "entered reachable bodies" {
			offset = strings.Index(source, "func sink128") + len("func ")
		}
		count := fixture.limit + 1
		if counter == "tracked slots per body" || counter == "forwarding hops" {
			count = fixture.refusalCount
		}
		message := fmt.Sprintf("%s:%d: helper summary budget exceeded: %s count %d exceeds %d", file, offset, counter, count, fixture.limit)
		if !localLimitFailure {
			message += " (owner=production)"
		}
		errors = append(errors, message)
		if counter == "inventory references" {
			errors = append(errors, "production helper-use inventory is incomplete; helper precision is disabled")
		}
	}
	return detections, violationEvents, errors
}

func a1GateBCallArgumentOffsets(source string) []int {
	var offsets []int
	for _, marker := range []string{"sink(c)", "hop00(c)"} {
		for _, call := range a1GateBOffsets(source, marker) {
			offsets = append(offsets, call+len(marker)-2)
		}
	}
	for index := 0; index < 129; index++ {
		marker := fmt.Sprintf("sink%03d(c)", index)
		for _, call := range a1GateBOffsets(source, marker) {
			offsets = append(offsets, call+len(marker)-2)
		}
	}
	for index := 1; index < 9; index++ {
		marker := fmt.Sprintf("hop%02d(conn)", index)
		for _, call := range a1GateBOffsets(source, marker) {
			offsets = append(offsets, call+len(marker)-5)
		}
	}
	return offsets
}

func a1GateBRefusalOffset(fixture a1GateBFixture) int {
	source := fixture.source
	switch fixture.counter {
	case "inventory references":
		refs := a1GateBOffsets(source, "= sink")
		return refs[len(refs)-1] + 2
	case "eligible direct calls":
		calls := a1GateBOffsets(source, "sink(c)")
		return calls[len(calls)-1]
	case "tracked object uses":
		uses := a1GateBOffsets(source, "conn.Close()")
		return uses[len(uses)-1]
	case "transfer work":
		return fixture.refusalAt
	case "tracked slots per body":
		return strings.Index(source, "func sink") + len("func ")
	case "forwarding hops":
		return strings.Index(source, "func hop00") + len("func ")
	case "entered reachable bodies":
		return strings.Index(source, "func sink128") + len("func ")
	default:
		return 0
	}
}

func a1GateBSortEvents(events []a1PublicEventOracle) []a1PublicEventOracle {
	ordered := a1PublicOrderedEvents(events)
	for start := 0; start < len(ordered); {
		end := start + 1
		for end < len(ordered) && ordered[end].file == ordered[start].file && ordered[end].offset == ordered[start].offset {
			end++
		}
		for left := start + 1; left < end; left++ {
			for right := left; right > start && ordered[right].evidence < ordered[right-1].evidence; right-- {
				ordered[right], ordered[right-1] = ordered[right-1], ordered[right]
			}
		}
		start = end
	}
	return ordered
}

func a1GateBRun(t *testing.T, fixture a1GateBFixture, bundle string) (*ScopedAnalysisResult, int, string, string) {
	t.Helper()
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", fixture.source)
	a1GateBWriteManifests(t, root)
	if fixture.counter != "transfer work" {
		writeFixture(t, root, "external_test.go", a1GateBExternalControl())
	}
	if bundle == "" {
		bundle = a1PublicPrepareExports(t, root)
	}
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatalf("public API analysis failed: %v", err)
	}
	var stdout, stderr strings.Builder
	code := runWithTypeExports(root, bundle, true, &stdout, &stderr)
	return result, code, stdout.String(), stderr.String()
}

func a1GateBAssertPublic(t *testing.T, fixture a1GateBFixture, expectedCode int) {
	t.Helper()
	if fixture.counter == "transfer work" {
		want := 65532
		if fixture.refusal {
			want++
		}
		a1GateBCheckWorkSource(t, fixture.source, want)
	}
	result, code, stdout, stderr := a1GateBRun(t, fixture, "")
	if result.Production.Errors == nil {
		result.Production.Errors = []string{}
	}
	if result.Tests.Errors == nil {
		result.Tests.Errors = []string{}
	}
	failed := fixture.refusal
	wantEvents, wantViolations, wantErrors := a1GateBExpected(fixture, failed)
	a1PublicAssertDetectionLedger(t, result.Production, wantEvents)
	a1PublicAssertViolationLedger(t, result.Production, wantViolations)
	if !reflect.DeepEqual(result.Production.Errors, wantErrors) {
		t.Fatalf("production Errors=%q want=%q", result.Production.Errors, wantErrors)
	}
	var wantTestEvents []a1PublicEventOracle
	if fixture.counter != "transfer work" {
		testSource := a1GateBExternalControl()
		wantTestEvents = append(wantTestEvents, a1GateBEvent("external_test.go", testSource, strings.Index(testSource, "net.Dial("), "net:connect:"+a1GateBTestTarget, "net.Dial connect call"))
	}
	if len(result.Tests.Detected) != len(wantTestEvents) || (len(wantTestEvents) != 0 && !reflect.DeepEqual(a1PublicActualEventLedger(result.Tests), a1GateBSortEvents(wantTestEvents))) || len(result.Tests.Violations) != 0 || len(result.Tests.Errors) != 0 || len(result.Tests.ParseErrors) != 0 || len(result.Tests.Banned) != 0 {
		t.Fatalf("unrelated tests owner changed during production case: %+v want events=%+v", result.Tests, wantTestEvents)
	}
	if len(result.Production.ParseErrors) != 0 || len(result.Production.Banned) != 0 {
		t.Fatalf("unexpected parse/banned ledger: parse=%v banned=%v", result.Production.ParseErrors, result.Production.Banned)
	}
	if code != expectedCode {
		t.Fatalf("CLI exit=%d want=%d; stdout=%q stderr=%q", code, expectedCode, stdout, stderr)
	}
	expectedStdout := a1PublicExpectedCLIWithViolations("production", wantEvents, wantViolations)
	if len(wantTestEvents) != 0 {
		expectedStdout += a1PublicExpectedCLIWithViolations("tests", wantTestEvents, nil)
	}
	if !failed && len(wantViolations) == 0 && len(wantErrors) == 0 && len(result.Tests.Errors) == 0 && len(result.Production.Violations) == 0 && len(result.Tests.Violations) == 0 {
		expectedStdout += fmt.Sprintf("ca-capability-analyzer: %s passed (production and tests)\n", result.Dir)
	}
	if stdout != expectedStdout {
		t.Fatalf("CLI stdout mismatch:\n got: %q\nwant: %q", stdout, expectedStdout)
	}
	var expectedStderr strings.Builder
	for _, message := range wantErrors {
		fmt.Fprintf(&expectedStderr, "ca-capability-analyzer: production: %s\n", message)
	}
	if stderr != expectedStderr.String() {
		t.Fatalf("CLI stderr=%q want=%q", stderr, expectedStderr.String())
	}
}

func TestA1PublicDefaultBodies128And129(t *testing.T) {
	t.Run("exact", func(t *testing.T) { a1GateBAssertPublic(t, a1GateBBodies(128), 0) })
	t.Run("plus_one", func(t *testing.T) { a1GateBAssertPublic(t, a1GateBBodies(129), 2) })
}

func TestA1PublicDefaultInventory4096And4097(t *testing.T) {
	t.Run("exact", func(t *testing.T) { a1GateBAssertPublic(t, a1GateBInventory(4096), 1) })
	t.Run("plus_one", func(t *testing.T) { a1GateBAssertPublic(t, a1GateBInventory(4097), 2) })
}

func TestA1PublicDefaultCalls512And513(t *testing.T) {
	for _, count := range []int{512, 513} {
		t.Run(fmt.Sprint(count), func(t *testing.T) {
			fixture := a1GateBOneSink(count)
			fixture.counter, fixture.limit = "eligible direct calls", 512
			fixture.refusal, fixture.refusalCount = count == 513, count
			fixture.coarseCalls, fixture.coarseClose = count == 513, count == 513
			expected := 0
			if count == 513 {
				expected = 2
			}
			a1GateBAssertPublic(t, fixture, expected)
		})
	}
}

func TestA1PublicDefaultTrackedUses4096And4097(t *testing.T) {
	for _, count := range []int{4096, 4097} {
		expected := 0
		if count == 4097 {
			expected = 2
		}
		t.Run(fmt.Sprint(count), func(t *testing.T) { a1GateBAssertPublic(t, a1GateBTrackedUses(count), expected) })
	}
}

func TestA1PublicDefaultTransferWork65536And65537(t *testing.T) {
	t.Run("exact", func(t *testing.T) { a1GateBAssertPublic(t, a1GateBWork(65532), 0) })
	t.Run("plus_one", func(t *testing.T) { a1GateBAssertPublic(t, a1GateBWork(65533), 2) })
}

func TestA1PublicDefaultSlots32And33(t *testing.T) {
	t.Run("exact", func(t *testing.T) { a1GateBAssertPublic(t, a1GateBSlots(31), 0) })
	t.Run("plus_one", func(t *testing.T) { a1GateBAssertPublic(t, a1GateBSlots(32), 2) })
}

func TestA1PublicDefaultHops8And9(t *testing.T) {
	t.Run("exact", func(t *testing.T) { a1GateBAssertPublic(t, a1GateBHops(8), 0) })
	t.Run("plus_one", func(t *testing.T) { a1GateBAssertPublic(t, a1GateBHops(9), 2) })
}

func TestA1PublicLocalSlotsAndPathsAreNotOwnerTotals(t *testing.T) {
	var source strings.Builder
	source.WriteString(a1GateBHeader())
	for helper := 0; helper < 2; helper++ {
		source.WriteString(fmt.Sprintf("func slot%02d(conn net.Conn) {\n", helper))
		for local := 0; local < 31; local++ {
			source.WriteString(fmt.Sprintf("var local%02d_%02d net.Conn\n_ = local%02d_%02d\n", helper, local, helper, local))
		}
		source.WriteString("_ = conn.Close()\n}\n")
	}
	for chain := 0; chain < 2; chain++ {
		for hop := 0; hop < 8; hop++ {
			if hop == 7 {
				source.WriteString(fmt.Sprintf("func path%d_%02d(conn net.Conn) { _ = conn.Close() }\n", chain, hop))
			} else {
				source.WriteString(fmt.Sprintf("func path%d_%02d(conn net.Conn) { path%d_%02d(conn) }\n", chain, hop, chain, hop+1))
			}
		}
	}
	source.WriteString("func production() {\n")
	for index, call := range []string{"slot00", "slot01", "path0_00", "path1_00"} {
		source.WriteString(fmt.Sprintf("c%d, _ := net.Dial(\"tcp\", \"%s\")\n%s(c%d)\n", index, a1GateBTarget, call, index))
	}
	source.WriteString("}\n")
	fixture := a1GateBFixture{source: source.String()}
	root := physicalTestDir(t)
	writeExportFixture(t, root)
	writeFixture(t, root, "client.go", fixture.source)
	a1PublicWriteNetworkGrants(t, root, a1GateBTarget)
	bundle := a1PublicPrepareExports(t, root)
	result, err := AnalyzeScopesWithTypeExports(root, bundle)
	if err != nil {
		t.Fatalf("public local-boundary control analysis: %v", err)
	}
	var stdout, stderr strings.Builder
	code := runWithTypeExports(root, bundle, true, &stdout, &stderr)
	want := make([]a1PublicEventOracle, 0, 4)
	for _, offset := range a1GateBOffsets(fixture.source, "net.Dial(") {
		want = append(want, a1GateBEvent("client.go", fixture.source, offset, "net:connect:"+a1GateBTarget, "net.Dial connect call"))
	}
	want = a1GateBSortEvents(want)
	a1PublicAssertDetectionLedger(t, result.Production, want)
	a1PublicAssertViolationLedger(t, result.Production, nil)
	if !result.Passed() || len(result.Production.Errors) != 0 || len(result.Tests.Errors) != 0 || len(result.Tests.Detected) != 0 || len(result.Tests.Violations) != 0 {
		t.Fatalf("two 32-slot bodies and two 8-hop paths must pass despite aggregate totals: %+v", result)
	}
	expectedStdout := a1PublicExpectedCLIWithViolations("production", want, nil)
	expectedStdout += fmt.Sprintf("ca-capability-analyzer: %s passed (production and tests)\n", result.Dir)
	if code != 0 || stdout.String() != expectedStdout || stderr.Len() != 0 {
		t.Fatalf("local boundary CLI mismatch: code=%d stdout=%q stderr=%q want=%q", code, stdout.String(), stderr.String(), expectedStdout)
	}
}

func a1GateBJoinedInventorySource(internal, external int) (string, string, string) {
	production := "package fixture\nimport \"net\"\nfunc production() { _, _ = net.Dial(\"tcp\", \"192.0.2.1:80\") }\n"
	var internalSource, externalSource strings.Builder
	internalSource.WriteString("package fixture\nimport \"net\"\nfunc internalHelper(conn net.Conn) {}\nfunc internalDial() { _, _ = net.Dial(\"tcp\", \"192.0.2.2:81\") }\n")
	externalSource.WriteString("package fixture_test\nimport \"net\"\nfunc externalHelper(conn net.Conn) {}\nfunc externalDial() { _, _ = net.Dial(\"tcp\", \"192.0.2.3:82\") }\n")
	for index := 0; index < internal; index++ {
		internalSource.WriteString(fmt.Sprintf("var internalValue%04d = internalHelper\n", index))
	}
	for index := 0; index < external; index++ {
		externalSource.WriteString(fmt.Sprintf("var externalValue%04d = externalHelper\n", index))
	}
	return production, internalSource.String(), externalSource.String()
}

func TestA1PublicDefaultJoinedTestInventory4096And4097(t *testing.T) {
	for _, test := range []struct {
		name     string
		internal int
		external int
		wantCode int
		wantErr  bool
	}{
		{name: "exact", internal: 2048, external: 2048, wantCode: 1},
		{name: "plus_one", internal: 2049, external: 2048, wantCode: 2, wantErr: true},
	} {
		t.Run(test.name, func(t *testing.T) {
			root := physicalTestDir(t)
			writeExportFixture(t, root)
			production, internal, external := a1GateBJoinedInventorySource(test.internal, test.external)
			writeFixture(t, root, "client.go", production)
			writeFixture(t, root, "internal_test.go", internal)
			writeFixture(t, root, "external_test.go", external)
			writeFixture(t, root, "required_capabilities.json", `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"192.0.2.1:80","justification":"Production dial baseline."}],"justification":"Joined inventory fixture."}`)
			writeFixture(t, root, testManifestName, `{"version":1,"package":"go/export-fixture","capabilities":[{"category":"net","action":"connect","target":"192.0.2.2:81","justification":"Internal-test dial baseline."},{"category":"net","action":"connect","target":"192.0.2.3:82","justification":"External-test dial baseline."}],"justification":"Joined inventory fixture."}`)
			if got := len(a1GateBOffsets(internal, "= internalHelper")); got != test.internal {
				t.Fatalf("independent internal source reference count=%d want=%d", got, test.internal)
			}
			if got := len(a1GateBOffsets(external, "= externalHelper")); got != test.external {
				t.Fatalf("independent external source reference count=%d want=%d", got, test.external)
			}
			bundle := a1PublicPrepareExports(t, root)
			result, err := AnalyzeScopesWithTypeExports(root, bundle)
			if err != nil {
				t.Fatalf("public joined-scope analysis: %v", err)
			}
			var stdout, stderr strings.Builder
			code := runWithTypeExports(root, bundle, true, &stdout, &stderr)
			var wantProduction, wantTests, wantTestViolations []a1PublicEventOracle
			wantProduction = append(wantProduction, a1GateBEvent("client.go", production, strings.Index(production, "net.Dial("), "net:connect:192.0.2.1:80", "net.Dial connect call"))
			wantTests = append(wantTests,
				a1GateBEvent("internal_test.go", internal, strings.Index(internal, "net.Dial("), "net:connect:192.0.2.2:81", "net.Dial connect call"),
				a1GateBEvent("external_test.go", external, strings.Index(external, "net.Dial("), "net:connect:192.0.2.3:82", "net.Dial connect call"),
			)
			for _, offset := range a1GateBOffsets(internal, "= internalHelper") {
				event := a1GateBEvent("internal_test.go", internal, offset+2, "net:*:*", "private network helper function value remains coarse")
				wantTests = append(wantTests, event)
				wantTestViolations = append(wantTestViolations, event)
			}
			for _, offset := range a1GateBOffsets(external, "= externalHelper") {
				event := a1GateBEvent("external_test.go", external, offset+2, "net:*:*", "private network helper function value remains coarse")
				wantTests = append(wantTests, event)
				wantTestViolations = append(wantTestViolations, event)
			}
			wantProduction = a1GateBSortEvents(wantProduction)
			wantTests = a1GateBSortEvents(wantTests)
			wantTestViolations = a1GateBSortEvents(wantTestViolations)
			a1PublicAssertDetectionLedger(t, result.Production, wantProduction)
			a1PublicAssertDetectionLedger(t, result.Tests, wantTests)
			a1PublicAssertViolationLedger(t, result.Production, nil)
			a1PublicAssertViolationLedger(t, result.Tests, wantTestViolations)
			if len(result.Production.Errors) != 0 || len(result.Production.ParseErrors) != 0 || len(result.Production.Banned) != 0 || len(result.Tests.ParseErrors) != 0 || len(result.Tests.Banned) != 0 {
				t.Fatalf("unexpected joined source intake state: production=%+v tests=%+v", result.Production, result.Tests)
			}
			wantErrors := []string{}
			if test.wantErr {
				offset := a1GateBOffsets(internal, "= internalHelper")[test.internal-1] + 2
				wantErrors = append(wantErrors, fmt.Sprintf("internal_test.go:%d: helper summary budget exceeded: inventory references count 4097 exceeds 4096 (owner=tests)", offset))
			}
			if len(result.Tests.Errors) != len(wantErrors) || (test.wantErr && !reflect.DeepEqual(result.Tests.Errors, wantErrors)) {
				t.Fatalf("tests Errors=%q want=%q", result.Tests.Errors, wantErrors)
			}
			if result.Production.Passed() == false {
				t.Fatalf("tests-owner inventory case changed production owner: %+v", result.Production)
			}
			if code != test.wantCode {
				t.Fatalf("CLI exit=%d want=%d stdout=%q stderr=%q", code, test.wantCode, stdout.String(), stderr.String())
			}
			wantStdout := a1PublicExpectedCLIWithViolations("production", wantProduction, nil)
			wantStdout += a1PublicExpectedCLIWithViolations("tests", wantTests, wantTestViolations)
			var wantStderr strings.Builder
			for _, message := range wantErrors {
				fmt.Fprintf(&wantStderr, "ca-capability-analyzer: tests: %s\n", message)
			}
			if stdout.String() != wantStdout || stderr.String() != wantStderr.String() {
				t.Fatalf("CLI ledger mismatch:\n got stdout=%q stderr=%q\nwant stdout=%q stderr=%q", stdout.String(), stderr.String(), wantStdout, wantStderr.String())
			}
		})
	}
}
