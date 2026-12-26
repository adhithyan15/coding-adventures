package npm

// The verdict on one action.

import (
	"errors"
	"sort"
	"strconv"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// Judge decides whether an action passed.
func (Pack) Judge(a kp.Action, r kp.TestRunResult, read kp.Reader, list kp.Lister) (kp.Verdict, error) {
	v := kp.Verdict{Passed: true}
	// A run ended by a signal arrives as -1.
	if r.Status != 0 {
		v.Fail("exit-status", "the run exited "+strconv.Itoa(r.Status))
	}
	switch a.Rule {
	case ruleInstall, ruleBuild:
		return v, nil
	case ruleTest:
		// Every reason is collected: a reader of the report should see them all
		// at once.
		judgeConfigText(&v, a, read)
		judgeSources(&v, read, list)
		judgeTestFiles(&v, a, read, list)
		judgeWarrant(&v, a, read)
		judgeEvidence(&v, a, string(r.TAP), read)
		judgeReport(&v, a, string(r.TAP))
		judgeCoverage(&v, r, a.Inputs)
		judgeRanges(&v, a, r, read) // adds failures, never removes one
		return v, nil
	}
	return kp.Verdict{}, errors.New("unknown rule " + a.Rule)
}

// judgeReport applies the KILN22 section 4.2 rules to one run's report.
func judgeReport(v *kp.Verdict, a kp.Action, out string) {
	rep, err := parseReport(out)
	if err != nil {
		v.Fail("unparseable-output", err.Error())
		return
	}
	var leaves []string
	seen := map[string]bool{}
	rep.walk(func(n *node, name string) {
		if n.directive != "" {
			v.Fail("skipped-or-todo", name+" # "+n.directive)
		}
		if !n.ok {
			v.Fail("test-failed", name)
		}
		if n.suite {
			return
		}
		if seen[name] {
			v.Fail("duplicate-test-name", name)
		}
		seen[name] = true
		leaves = append(leaves, name)
		v.Tests = append(v.Tests, kp.Test{Name: name, Passed: n.ok && n.directive == ""})
	})
	for _, n := range rep.top {
		if !n.suite && len(n.children) == 0 && isFile(n.name, a.TestFiles) {
			v.Fail("file-level-result", n.name+" reported no tests of its own")
		}
	}
	compareNames(v, leaves, a.Tests)
	counts := []struct {
		name string
		want int
	}{{"fail", 0}, {"skipped", 0}, {"todo", 0}, {"cancelled", 0}, {"pass", len(leaves)}, {"tests", len(leaves)}}
	for _, c := range counts {
		got, err := summary(rep.after, c.name)
		if err != nil {
			v.Fail("unparseable-output", err.Error())
		} else if got != c.want {
			v.Fail("summary-mismatch", c.name+" is "+strconv.Itoa(got)+", expected "+strconv.Itoa(c.want))
		}
	}
}

// isFile reports whether a result is named after one of the test files, as the
// runner does for a file that reports nothing else.
func isFile(name string, files []string) bool {
	clean := strings.ReplaceAll(name, `\`, "/")
	for _, f := range files {
		if clean == f || strings.HasSuffix(clean, "/"+f) {
			return true
		}
	}
	return false
}

// compareNames requires the reported tests to be exactly the declared ones.
func compareNames(v *kp.Verdict, got, want []string) {
	if len(want) == 0 {
		v.Fail("test-missing", "no test names are declared")
	}
	count := map[string]int{}
	for _, w := range want {
		count[w]++
	}
	for _, g := range got {
		count[g]--
	}
	names := make([]string, 0, len(count))
	for n := range count {
		names = append(names, n)
	}
	sort.Strings(names)
	for _, n := range names {
		switch {
		case count[n] > 0:
			v.Fail("test-missing", "declared but not reported: "+n)
		case count[n] < 0:
			v.Fail("test-undeclared", "reported but not declared: "+n)
		}
	}
}
