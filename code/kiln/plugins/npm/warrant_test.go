package npm

import (
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const fakeWarrant = `warrant x v1
  -- example not_a_block:
  example one:
    f(1) == 1
  claim all:
    forall n: Nat. f(n) == n
`

// warrantVerdict judges only the name check, over a fake file.
func warrantVerdict(action, file string, tests ...string) kp.Verdict {
	v := kp.Verdict{Passed: true}
	host := fakeHost{files: map[string]string{"../x.warrant": file}}
	judgeWarrant(&v, kp.Action{Name: action, Inputs: []string{"src/a.ts", "../x.warrant"}, Tests: tests}, host)
	return v
}

func TestWarrantNamesMustMatchBothWays(t *testing.T) {
	for action, name := range map[string]string{"unit": "warrant example one", "property": "warrant claim all"} {
		if v := warrantVerdict(action, fakeWarrant, "suite > "+name, "suite > something else"); !v.Passed {
			t.Error(action, v.Failures)
		}
		if v := warrantVerdict(action, fakeWarrant, name); !v.Passed {
			t.Error(action, "without a suite:", v.Failures)
		}
		// A block with no test.
		refused(t, warrantVerdict(action, fakeWarrant, "suite > something else"), "warrant-names")
		// A test with no block.
		refused(t, warrantVerdict(action, fakeWarrant, name, name+"_2"), "warrant-names")
	}
	// An example added to the file without a test.
	refused(t, warrantVerdict("unit", fakeWarrant+"  example two:\n    f(2) == 2\n", "warrant example one"), "warrant-names")
}

func TestWarrantNamesRefuseWhatTheyCannotCheck(t *testing.T) {
	refused(t, warrantVerdict("bounds", fakeWarrant, "warrant example one"), "warrant-names")
	refused(t, warrantVerdict("unit", "warrant x v1\n"), "warrant-names")
	v := kp.Verdict{Passed: true}
	judgeWarrant(&v, kp.Action{Name: "unit", Inputs: []string{"../missing.warrant"}}, fakeHost{})
	refused(t, v, "source-unreadable")
}

// A header the check cannot read fails it; it is not skipped.
func TestWarrantHeadersThatCannotBeReadFail(t *testing.T) {
	for label, more := range map[string]string{
		"a trailing comment":      "  example two: -- why\n    f(2) == 2\n",
		"column 0":                "example two:\n    f(2) == 2\n",
		"a claim at column 0":     "claim more:\n    true\n",
		"no colon":                "  example two\n",
		"a name it cannot read":   "  example two-b:\n",
		"a parameter list":        "  claim more(n):\n",
		"a no-break space indent": "\u00a0 example two:\n",
		"a bare carriage return":  "  -- x\rexample two:\n",
		"a byte order mark":       "\ufeffexample two:\n",
		"the same name twice":     "  example one:\n    f(1) == 1\n",
	} {
		t.Run(label, func(t *testing.T) {
			refused(t, warrantVerdict("unit", fakeWarrant+more, "warrant example one"), "warrant-names")
		})
	}
	// Windows line ends, a comment and a longer word are not openings.
	crlf := strings.ReplaceAll(fakeWarrant, "\n", "\r\n") + "  -- claim nothing\r\n  claims of no kind\r\n"
	if v := warrantVerdict("unit", crlf, "warrant example one"); !v.Passed {
		t.Error(v.Failures)
	}
}

func TestWarrantTestNamesAreStrict(t *testing.T) {
	// One name in two suites is two tests for one block.
	refused(t, warrantVerdict("unit", fakeWarrant, "a > warrant example one", "b > warrant example one"), "warrant-names")
	// A test of the other kind.
	refused(t, warrantVerdict("unit", fakeWarrant, "warrant example one", "warrant claim all"), "warrant-names")
	refused(t, warrantVerdict("property", fakeWarrant, "warrant claim all", "warrant example one"), "warrant-names")
	refused(t, warrantVerdict("unit", fakeWarrant, "warrant example one", "warrant other one"), "warrant-names")
}

func TestWarrantNeedsItsFile(t *testing.T) {
	judged := func(a kp.Action) kp.Verdict {
		v := kp.Verdict{Passed: true}
		judgeWarrant(&v, a, fakeHost{files: map[string]string{"../x.warrant": fakeWarrant}})
		return v
	}
	// A "warrant ..." test where there is no file.
	for _, action := range []string{"unit", "property", "bounds"} {
		refused(t, judged(kp.Action{Name: action, Tests: []string{"s > warrant example one"}}), "warrant-names")
	}
	// The package has a file, so unit and property must declare it, and others need not.
	for _, action := range []string{"unit", "property"} {
		refused(t, judged(kp.Action{Name: action, PackageWarrants: []string{"../x.warrant"}}), "warrant-names")
	}
	if v := judged(kp.Action{Name: "bounds", PackageWarrants: []string{"../x.warrant"}, Tests: []string{"s > t"}}); !v.Passed {
		t.Error(v.Failures)
	}
}

// Expand tells every test action of the package's Warrant files, whether an
// action declares one or the package holds one.
func TestExpandTellsActionsTheWarrantFiles(t *testing.T) {
	got := packageWarrants([]kp.Declared{{Inputs: []string{"src/a.ts", "../x.warrant"}}},
		map[string]string{"own.warrant": "doc", "README.md": "doc"})
	if strings.Join(got, " ") != "../x.warrant own.warrant" {
		t.Fatal(got)
	}
	host := newHost()
	host.files["own.warrant"] = fakeWarrant
	files := roles()
	files["own.warrant"] = "doc"
	frag, err := New().Expand(kp.Declaration{Actions: declared(), Files: files}, host)
	if err != nil {
		t.Fatal(err)
	}
	if got := strings.Join(frag.Actions[2].PackageWarrants, " "); got != "own.warrant" {
		t.Fatal(got)
	}
}

// The name check is part of the pack's verdict: without the call in Judge this
// run passes.
func TestJudgeHoldsTestsToWarrantNames(t *testing.T) {
	host := newHost()
	a := unit(t)
	run := func(a kp.Action) kp.Verdict {
		r := kp.TestRunResult{TAP: []byte(tapOf(good())), LCOV: []byte(goodRecords)}
		compiledEmpty(&a, &r)
		v, err := New().Judge(a, r, host, host)
		if err != nil {
			t.Fatal(err)
		}
		return v
	}
	if v := run(a); !v.Passed {
		t.Fatal(v.Failures)
	}
	a.PackageWarrants = []string{"../x.warrant"}
	refused(t, run(a), "warrant-names")
}
