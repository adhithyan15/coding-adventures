package npm

// Judging the never-pass run (KILN22 section 4.2, decision P19; the marker
// grammar is TF01a section 6.1).
//
// Under the preload every assertion fails.  A test that still passes checks
// nothing.  A test that fails for some other reason has not shown that its own
// assertion was reached, so each test must also carry a marker:
//
//	not ok 1 - adds
//	  ---
//	  failureType: 'testCodeFailure'
//	  error: 'sabotage never-pass: every assertion fails'
//	  ...
//	# tf-never-pass: asserted "math > adds"
//
// The exit status is not consulted: it is nonzero whenever the mode works.
//
// What this cannot catch: a test can print an asserted marker itself; a
// determined author can detect the mode from error messages; and a trivial
// assertion satisfies the rule (only mutation testing would catch that).

import (
	"encoding/json"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const (
	markerPrefix     = "# tf-never-pass: "
	neverPassMessage = "sabotage never-pass: every assertion fails"
)

// unescape undoes the reporter's escaping in one left-to-right pass.
var unescape = strings.NewReplacer(`\\`, `\`, `\#`, "#")

// judgeNeverPass requires every expected name ("suite > test") to have failed
// by its own assertion.
func judgeNeverPass(v *kp.Verdict, out string, want []string) {
	asserted := map[string]bool{}
	marked := map[string]bool{}
	for _, line := range strings.Split(out, "\n") {
		rest, ok := strings.CutPrefix(strings.TrimLeft(strings.TrimSuffix(line, "\r"), " "), markerPrefix)
		if !ok {
			continue
		}
		kind, quoted, _ := strings.Cut(unescape.Replace(rest), " ")
		var name string
		if (kind != "asserted" && kind != "no-assertion") || json.Unmarshal([]byte(quoted), &name) != nil {
			v.Fail("bad-marker", "a never-pass marker cannot be read: "+clip(rest))
			continue
		}
		// A test can print a marker itself, so anything beyond exactly one
		// per expected name is taken as forgery.
		if marked[name] {
			v.Fail("bad-marker", "two markers for "+clip(name))
		}
		// A test can print a marker itself, so anything beyond exactly one per
		// expected name is taken as forgery.
		if !contains(want, name) {
			v.Fail("unexpected-marker", "a marker names no expected test: "+clip(name))
		}
		if !contains(want, name) {
			v.Fail("unexpected-marker", "a marker names no expected test: "+clip(name))
		}
		marked[name] = true
		if kind == "asserted" {
			asserted[name] = true
		} else {
			v.Fail("no-assertion", clip(name)+" asserted nothing")
		}
	}
	rep, err := parseReport(out)
	if err != nil {
		v.Fail("unparseable-output", err.Error())
		return
	}
	var leaves []string
	rep.walk(func(n *node, name string) {
		if n.directive != "" {
			v.Fail("skipped-or-todo", name+" # "+n.directive)
		}
		if n.suite {
			return
		}
		leaves = append(leaves, name)
		if n.ok {
			v.Fail("passed-under-never-pass", name)
		}
		for _, line := range n.yaml {
			if kind, ok := strings.CutPrefix(line, "failureType: "); ok && (kind == "'hookFailed'" || kind == "'cancelledByParent'") {
				v.Fail("never-reached", name+" failed with "+kind)
			}
			if message, ok := strings.CutPrefix(line, "error: "); ok && message != "'"+neverPassMessage+"'" {
				v.Fail("failed-for-another-reason", name)
			}
		}
		if !asserted[name] {
			v.Fail("no-asserted-marker", name)
		}
	})
	compareNames(v, leaves, want)
}
