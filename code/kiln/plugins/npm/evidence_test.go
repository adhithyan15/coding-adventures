package npm

import (
	"slices"
	"strconv"
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const (
	codesContract = "warrant x v1\n  error E = ONE | TWO -- both\n  -- error F = NOT_READ\n"
	oneCase       = "properties > holds"
	target        = "fuzz > fuzz target bytes"
	plain         = "fuzz > an injected refusal"
)

func evidenceRecord(kind, value, test string) string {
	return "# kiln-evidence " + kind + " " + value + " " + test + "\n"
}

// campaign is every record one passing fuzz target prints.
func campaign(test string) string {
	return evidenceRecord("iterations", "20000", test) + evidenceRecord("accepted", "1000", test) +
		evidenceRecord("code", "ONE", test) + evidenceRecord("code", "TWO", test)
}

// evidence judges only the evidence rules, over a fake contract.
func evidence(action string, floors kp.Floors, contract, out string, tests ...string) kp.Verdict {
	v := kp.Verdict{Passed: true}
	host := fakeHost{files: map[string]string{"../x.warrant": contract}}
	a := kp.Action{Name: action, Tests: tests, Floors: floors, PackageWarrants: []string{"../x.warrant"}}
	judgeEvidence(&v, a, out, host)
	return v
}

func property(out string) kp.Verdict {
	return evidence("property", kp.Floors{}, codesContract, out, oneCase)
}

func fuzz(out string) kp.Verdict {
	return evidence("fuzz", kp.Floors{}, codesContract, out, target, plain)
}

func TestEvidenceAtTheFloorsPasses(t *testing.T) {
	if v := property("TAP version 13\n" + evidenceRecord("cases", "1000", oneCase)); !v.Passed {
		t.Error(v.Failures)
	}
	// Indented, as a diagnostic inside a suite is, and with CRLF.
	if v := property("    " + strings.ReplaceAll(evidenceRecord("cases", "5000", oneCase), "\n", "\r\n")); !v.Passed {
		t.Error(v.Failures)
	}
	// A code may be reached more than once.
	if v := fuzz(campaign(target) + evidenceRecord("code", "ONE", target)); !v.Passed {
		t.Error(v.Failures)
	}
}

func TestEvidenceNamesAreUnescaped(t *testing.T) {
	name := `s > a # b \ c`
	out := `# kiln-evidence cases 1000 s > a \# b \\ c` + "\n"
	if v := evidence("property", kp.Floors{}, codesContract, out, name); !v.Passed {
		t.Error(v.Failures)
	}
}

// CWE-693 (protection mechanism failure): a change that weakens its own tests.
func TestCWE693_ALoweredCountIsRefused(t *testing.T) {
	refused(t, property(evidenceRecord("cases", "999", oneCase)), "evidence-below-floor")
	refused(t, property(""), "evidence-missing")
	for _, lowered := range [][2]string{{"iterations", "19999"}, {"accepted", "999"}} {
		was := map[string]string{"iterations": "20000", "accepted": "1000"}[lowered[0]]
		out := strings.Replace(campaign(target), evidenceRecord(lowered[0], was, target), evidenceRecord(lowered[0], lowered[1], target), 1)
		refused(t, fuzz(out), "evidence-below-floor")
		out = strings.Replace(campaign(target), evidenceRecord(lowered[0], was, target), "", 1)
		refused(t, fuzz(out), "evidence-missing")
	}
}

func TestCWE693_EveryPropertyAndEveryTargetIsHeld(t *testing.T) {
	v := evidence("property", kp.Floors{}, codesContract, evidenceRecord("cases", "1000", oneCase), oneCase, "properties > other")
	refused(t, v, "evidence-missing")
	other := "fuzz > fuzz target tokens"
	v = evidence("fuzz", kp.Floors{}, codesContract, campaign(target), target, other)
	refused(t, v, "evidence-missing")
	// No target at all.
	refused(t, evidence("fuzz", kp.Floors{}, codesContract, "", plain), "evidence-missing")
	// A target moved to an action that holds it to nothing.
	refused(t, evidence("unit", kp.Floors{}, codesContract, "", target), "evidence-record")
}

func TestAMarkerRaisesAFloorAndNeverLowersOne(t *testing.T) {
	raised := kp.Floors{Cases: 2000, Iterations: 30000, Accepted: 1001}
	refused(t, evidence("property", raised, codesContract, evidenceRecord("cases", "1999", oneCase), oneCase), "evidence-below-floor")
	v := evidence("fuzz", raised, codesContract, campaign(target), target)
	if n := len(v.Failures); n != 2 {
		t.Error("want both raised fuzz floors to fail", v.Failures)
	}
	low := kp.Floors{Cases: 1, Iterations: 1, Accepted: 1}
	refused(t, evidence("property", low, codesContract, evidenceRecord("cases", "999", oneCase), oneCase), "evidence-below-floor")
}

// The codes come from the contract: a test cannot drop one.
func TestCWE693_AnUnreachedOrInventedCodeIsRefused(t *testing.T) {
	refused(t, fuzz(strings.Replace(campaign(target), evidenceRecord("code", "TWO", target), "", 1)), "evidence-code-missing")
	refused(t, fuzz(campaign(target)+evidenceRecord("code", "THREE", target)), "evidence-code-unknown")
}

func TestTheContractOfTheCodesMustBeReadable(t *testing.T) {
	refused(t, evidence("fuzz", kp.Floors{}, "  error E =\n    ONE\n", campaign(target), target), "contract-unreadable")
	v := kp.Verdict{Passed: true}
	a := kp.Action{Name: "fuzz", Tests: []string{target}, PackageWarrants: []string{"../gone.warrant"}}
	judgeEvidence(&v, a, campaign(target), fakeHost{})
	refused(t, v, "source-unreadable")
	// A package with no contract states no code, so none may be reached.
	a.PackageWarrants = nil
	v = kp.Verdict{Passed: true}
	judgeEvidence(&v, a, campaign(target), fakeHost{})
	refused(t, v, "evidence-code-unknown")
	v = kp.Verdict{Passed: true}
	judgeEvidence(&v, a, evidenceRecord("iterations", "20000", target)+evidenceRecord("accepted", "1000", target), fakeHost{})
	if !v.Passed {
		t.Error(v.Failures)
	}
}

// CWE-20: a record that cannot be read, or that could hide another, fails.
func TestCWE20_BadRecordsFail(t *testing.T) {
	good := evidenceRecord("cases", "1000", oneCase)
	for _, bad := range []string{
		"# kiln-evidence\n",
		"# kiln-evidenced cases 1000 " + oneCase + "\n",
		evidenceRecord("cases", "-1", oneCase),
		evidenceRecord("cases", "1e9", oneCase),
		evidenceRecord("cases", "1234567890123", oneCase),
		evidenceRecord("code", "lower", oneCase),
		evidenceRecord("speed", "1", oneCase),
		"# kiln-evidence cases 1000\n",
		evidenceRecord("cases", "1000", "properties > not declared"),
		good, // twice
	} {
		refused(t, property(good+bad), "evidence-record")
	}
	// A test that is not a target may print nothing in fuzz.
	refused(t, fuzz(campaign(target)+evidenceRecord("code", "ONE", plain)), "evidence-record")
}

func TestEvidenceFailuresAreCapped(t *testing.T) {
	out := strings.Repeat("# kiln-evidence\n", warrantShown+7)
	v := property(evidenceRecord("cases", "1000", oneCase) + out)
	last := v.Failures[len(v.Failures)-1]
	if len(v.Failures) != warrantShown+1 || last.Detail != "+7 more" {
		t.Error(len(v.Failures), last)
	}
}

// Other actions print what they like.
func TestOtherActionsAreNotHeldToEvidence(t *testing.T) {
	if v := evidence("bounds", kp.Floors{}, codesContract, "# kiln-evidence\n", "b > a"); !v.Passed {
		t.Error(v.Failures)
	}
}

func TestErrorCodesAreReadFromAContract(t *testing.T) {
	text := "warrant x v1\r\n  -- héllo\r\n\r\n  error A = X_1|Y\r\n  error B = Y | Z\r\n  example e:\r\n    f(x) == 1 || 2\r\n"
	got, err := Pack{}.ContractErrors([]byte(text))
	if err != nil || !slices.Equal(got, []string{"X_1", "Y", "Z"}) {
		t.Error(got, err)
	}
	if got, err := errorCodes("warrant x v1\n"); err != nil || len(got) != 0 {
		t.Error(got, err)
	}
}

// Nothing that may be a declaration is passed over.
func TestCWE20_ADisguisedOrSplitErrorDeclarationIsRefused(t *testing.T) {
	var many []string
	for i := 0; i <= maxCodes; i++ {
		many = append(many, "C"+strconv.Itoa(i))
	}
	for _, bad := range []string{
		"  error E = ONE |\n    TWO\n",
		"  error E = ONE\n    | TWO\n",
		"  error E = ONE\n\n  -- note\n    | TWO\n",
		"  ERROR E = ONE\n",
		"error E = ONE\n",
		"  error E = one\n",
		"  error E(x) = ONE\n",
		"  err\u200bor E = ONE\n",
		"  error E = " + strings.Join(many, " | ") + "\n",
	} {
		if got, err := errorCodes(bad); err == nil {
			t.Error("read", strconv.Quote(bad[:min(len(bad), 30)]), len(got))
		}
	}
}

// The rule is part of the whole verdict, not a function nobody calls.
func TestJudgeHoldsAPropertyRunToItsEvidence(t *testing.T) {
	a := unit(t)
	a.Name = "property"
	a.Tests = []string{"RoundTrip > empty", "RoundTrip > single bytes"}
	v, err := New().Judge(a, kp.TestRunResult{TAP: []byte(tapOf(good()))}, newHost(), newHost())
	if err != nil {
		t.Fatal(err)
	}
	refused(t, v, "evidence-missing")
}

// A test outside any suite is its own name.
func TestATargetNeedsNoSuite(t *testing.T) {
	name := "fuzz target alone"
	if v := evidence("fuzz", kp.Floors{}, codesContract, campaign(name), name); !v.Passed {
		t.Error(v.Failures)
	}
}

// CWE-400: a code from test output is bounded, and so is what a message says.
func TestCWE400_ALongCodeIsRefusedAndClipped(t *testing.T) {
	long := strings.Repeat("A", 65)
	v := fuzz(campaign(target) + evidenceRecord("code", long, target))
	refused(t, v, "evidence-record")
	v = fuzz(campaign(target) + evidenceRecord("code", strings.Repeat("A", 100_000), target))
	for _, f := range v.Failures {
		if len(f.Detail) > 300 {
			t.Error("unclipped", len(f.Detail))
		}
	}
	if got, err := errorCodes("  error E = " + long + "\n"); err == nil {
		t.Error(got)
	}
	if _, err := errorCodes("  error E = " + long[:64] + "\n"); err != nil {
		t.Error(err)
	}
}

func TestCWE693_RemovedEvidenceIsNamed(t *testing.T) {
	test := func(tests ...string) kp.Declared { return kp.Declared{Rule: ruleTest, Tests: tests} }
	base := map[string]kp.Declared{"property": test("p"), "fuzz": test(target, "fuzz > fuzz target two", plain)}
	removed := func(head map[string]kp.Declared) int { return len(Pack{}.EvidenceRemoved(base, head)) }
	if n := removed(base); n != 0 {
		t.Error(n)
	}
	// A renamed target keeps the count.
	if n := removed(map[string]kp.Declared{"property": test("p"), "fuzz": test(target, "fuzz > fuzz target new")}); n != 0 {
		t.Error(n)
	}
	if n := removed(map[string]kp.Declared{"fuzz": base["fuzz"]}); n != 2 {
		t.Error(n)
	}
	// Removing the action removes its targets too.
	if n := removed(map[string]kp.Declared{"property": base["property"]}); n != 2 {
		t.Error(n)
	}
	if n := removed(map[string]kp.Declared{"property": {Rule: ruleBuild}, "fuzz": base["fuzz"]}); n != 2 {
		t.Error(n)
	}
	if n := removed(map[string]kp.Declared{"property": base["property"], "fuzz": test(target, plain)}); n != 1 {
		t.Error(n)
	}
	// A property dropped or moved to another action, however many remain.
	two := map[string]kp.Declared{"property": test("p", "q")}
	moved := map[string]kp.Declared{"property": test("p"), "unit": test("q")}
	if got := (Pack{}).EvidenceRemoved(two, moved); len(got) != 2 || got[0] != "property tests went from 2 to 1" {
		t.Error(got)
	}
	// A package that never had them loses nothing.
	if got := (Pack{}).EvidenceRemoved(nil, base); got != nil {
		t.Error(got)
	}
}

// CWE-693: a placeholder in a moved test's place keeps every count, so the
// names are held too.
func TestCWE693_AMovedPropertyOrTargetIsNamed(t *testing.T) {
	test := func(tests ...string) kp.Declared { return kp.Declared{Rule: ruleTest, Tests: tests} }
	const real, moving = "s > real property", "fuzz > fuzz target real"
	base := map[string]kp.Declared{"property": test(real), "fuzz": test(moving, plain), "unit": test("u")}
	head := func(property, fuzz, unit kp.Declared) map[string]kp.Declared {
		return map[string]kp.Declared{"property": property, "fuzz": fuzz, "unit": unit}
	}
	check := func(got []string, want ...string) {
		t.Helper()
		if !slices.Equal(got, want) {
			t.Errorf("got %q, wanted %q", got, want)
		}
	}
	// A property moved to unit, a placeholder in its place.
	check(Pack{}.EvidenceRemoved(base, head(test("s > placeholder"), base["fuzz"], test("u", real))),
		`the property test "s > real property" of the property action is in the unit action`)
	// Copied there, not yet moved.
	check(Pack{}.EvidenceRemoved(base, head(base["property"], base["fuzz"], test("u", real))),
		`the property test "s > real property" of the property action is in the unit action`)
	// A target renamed without its prefix, moved or left where it was.
	const named = `the fuzz target "fuzz > fuzz target real" of the fuzz action `
	for _, spelling := range []string{"fuzz > real", moving} {
		check(Pack{}.EvidenceRemoved(base, head(base["property"], test("fuzz > fuzz target dummy", plain), test("u", spelling))),
			named+"is in the unit action")
	}
	check(Pack{}.EvidenceRemoved(base, head(base["property"], test("fuzz > fuzz target dummy", "fuzz > real", plain), base["unit"])),
		named+`is in the fuzz action without "fuzz target "`)
	// Exactly one prefix is stripped, suites are kept and case is not folded.
	for _, other := range []string{"real", "fuzz > fuzz target fuzz target real", "fuzz > Real", "S > real property"} {
		check(Pack{}.EvidenceRemoved(base, head(base["property"], base["fuzz"], test("u", other))))
	}
	// A genuinely new property and target, with nothing moved.
	check(Pack{}.EvidenceRemoved(base, head(test(real, "s > new property"), test(moving, plain, "fuzz > fuzz target new"), test("u", "new unit"))))
}
