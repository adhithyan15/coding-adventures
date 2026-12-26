package npm

import (
	"fmt"
	"slices"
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

// A header can be disguised from a reader, and from a pattern.
func TestWarrantDisguisedHeadersFail(t *testing.T) {
	for label, more := range map[string]string{
		"a zero-width space before":      "  \u200bexample two:\n",
		"a byte order mark in indent":    "  \ufeffexample two:\n",
		"a NUL in the indent":            "  \x00example two:\n",
		"a form feed in the indent":      "\f example two:\n",
		"a capital E":                    "  Example two:\n",
		"capitals":                       "  CLAIM more:\n",
		"a Cyrillic e":                   "  \u0435xample two:\n",
		"a fullwidth e":                  "  \uff45xample two:\n",
		"a zero-width space in the word": "  exam\u200bple two:\n",
		"a NUL after the name":           "  example two\x00:\n",
		"a hidden mark before a comment": "  \u200b-- example two:\n",
	} {
		t.Run(label, func(t *testing.T) {
			refused(t, warrantVerdict("unit", fakeWarrant+more, "warrant example one"), "warrant-names")
		})
	}
	// Anything may follow "--".
	file := fakeWarrant + "  -- caf\u00e9 \u200b\n    f(1) == 1 -- \u00e9\n"
	if v := warrantVerdict("unit", file, "warrant example one"); !v.Passed {
		t.Error(v.Failures)
	}
}

// "example x: -- why" is valid Warrant, and the block counts.
func TestWarrantHeaderMayEndInAComment(t *testing.T) {
	file := fakeWarrant + "  example two: -- why\n    f(2) == 2\n"
	if v := warrantVerdict("unit", file, "warrant example one", "warrant example two"); !v.Passed {
		t.Error(v.Failures)
	}
	refused(t, warrantVerdict("unit", file, "warrant example one"), "warrant-names")
}

// Failures come in one order, and no list of them is longer than fifty.
func TestWarrantFailuresAreSortedAndCapped(t *testing.T) {
	many := func(format string) (out []string) {
		for i := 0; i < 60; i++ {
			out = append(out, fmt.Sprintf(format, i))
		}
		return out
	}
	check := func(v kp.Verdict, last string) {
		t.Helper()
		var got []string
		for _, f := range v.Failures {
			got = append(got, f.Detail)
		}
		if len(got) != warrantShown+1 || got[len(got)-1] != last {
			t.Fatal(len(got), got[len(got)-1])
		}
	}
	// Bad lines: in the file's order.
	check(warrantVerdict("unit", fakeWarrant+strings.Join(many("Example e%02d:\n"), ""), "warrant example one"),
		"../x.warrant: +10 more")
	// Tests with no block: by name, whatever order they are declared in.
	tests := many("warrant example t%02d")
	slices.Reverse(tests)
	v := warrantVerdict("unit", fakeWarrant, append(tests, "warrant example one")...)
	check(v, "action unit: +10 more")
	if !strings.HasSuffix(v.Failures[0].Detail, "warrant example t00") || !strings.HasSuffix(v.Failures[49].Detail, "t49") {
		t.Fatal(v.Failures[0], v.Failures[49])
	}
	// The same where there is no file.
	stray := kp.Verdict{Passed: true}
	judgeWarrant(&stray, kp.Action{Name: "bounds", Tests: tests}, fakeHost{})
	check(stray, "action bounds: +10 more")
	if !strings.HasSuffix(stray.Failures[0].Detail, "t00") {
		t.Fatal(stray.Failures[0])
	}
}

// The gate's question: do the declared tests stand for every block?
func TestCoversContract(t *testing.T) {
	declared := map[string]kp.Declared{
		"unit":     {Tests: []string{"s > warrant example one"}},
		"property": {Tests: []string{"warrant claim all", "warrant claim extra"}},
	}
	covered, err := New().CoversContract([]byte(fakeWarrant), declared)
	if err != nil || !covered {
		t.Fatal(covered, err)
	}
	for _, more := range []string{"  example two:\n    true\n", "  claim more:\n    true\n"} {
		if covered, err := New().CoversContract([]byte(fakeWarrant+more), declared); err != nil || covered {
			t.Error(more, covered, err)
		}
	}
	// An example is met by unit's tests only.
	swapped := map[string]kp.Declared{"unit": declared["property"], "property": declared["unit"]}
	if covered, err := New().CoversContract([]byte(fakeWarrant), swapped); err != nil || covered {
		t.Error(covered, err)
	}
	for _, text := range []string{"warrant x v1\n", fakeWarrant + "example two:\n", fakeWarrant + "  example one:\n"} {
		if _, err := New().CoversContract([]byte(text), declared); err == nil {
			t.Error("read", text)
		}
	}
}

// A block is removed in two steps: the contract first, while base's copy still
// names the test, and the test once neither copy does (KILN22 section 5.1).
func TestATestMayBeNamedByTheBaseCopy(t *testing.T) {
	const both = "warrant x v1\n  example one:\n    true\n  example two:\n    true\n"
	const without = "warrant x v1\n  example one:\n    true\n"
	const renamed = "warrant x v1\n  example one:\n    true\n  example three:\n    true\n"
	one, two, three := "warrant example one", "warrant example two", "warrant example three"
	judged := func(head, base string, tests ...string) kp.Verdict {
		v := kp.Verdict{Passed: true}
		host := fakeHost{files: map[string]string{"../x.warrant": head}}
		judgeWarrant(&v, kp.Action{Name: "unit", Inputs: []string{"../x.warrant"}, Tests: tests,
			PriorContracts: map[string][]byte{"../x.warrant": []byte(base)}}, host)
		return v
	}
	for label, v := range map[string]kp.Verdict{
		"step 1: the block goes, its test stays": judged(without, both, one, two),
		"step 2: the test goes":                  judged(without, without, one),
		"rename 1: the new block and its test":   judged(both+"  example three:\n    true\n", both, one, two, three),
		"rename 2: the old block goes":           judged(renamed, both+"  example three:\n    true\n", one, two, three),
		"rename 3: the old test goes":            judged(renamed, renamed, one, three),
	} {
		if !v.Passed {
			t.Error(label, v.Failures)
		}
	}
	// Named by neither copy, which is also where the tree stands between the
	// two steps.
	refused(t, judged(without, without, one, two), "warrant-names")
	// Head's blocks are still required whatever base holds.
	refused(t, judged(both, without, one), "warrant-names")
	// A base copy that cannot be read is not ignored.
	refused(t, judged(without, "example two:\n", one), "warrant-names")
}
