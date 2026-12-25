package npm

// The name check of KILN22 section 10.4.
//
// A package may have a Warrant file that states its behaviour: `example` blocks
// (one input, one answer) and `claim` blocks (true for all inputs).  When an
// action declares that file as an input, its tests must include exactly one
// test per block of its kind:
//
//	action     blocks    test name
//	unit       example   warrant example <name>
//	property   claim     warrant claim <name>
//
// The set of names must be equal both ways.  The declared names already equal
// the names that ran (tap.go, judge.go), so comparing the declared ones is
// enough.
//
// What this does not show: that a test's body says what the block says.  Only
// a Warrant compiler could, and the TypeScript one cannot read the pilot's
// file (KILN22 section 14, Q7).

import (
	"regexp"
	"sort"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// warrantKinds maps an action to the kind of block its tests stand for.
var warrantKinds = map[string]string{"unit": "example", "property": "claim"}

// warrantBlock is a block's opening line.  A comment line starts with "--", so
// it cannot match.
var warrantBlock = regexp.MustCompile(`(?m)^[ \t]+(example|claim)[ \t]+([A-Za-z0-9_]+)[ \t]*:[ \t\r]*$`)

func judgeWarrant(v *kp.Verdict, a kp.Action, read kp.Reader) {
	for _, in := range a.Inputs {
		if !strings.HasSuffix(in, ".warrant") {
			continue
		}
		kind, known := warrantKinds[a.Name]
		if !known {
			v.Fail("warrant-names", "action "+a.Name+" declares a Warrant file but stands for none of its blocks")
			continue
		}
		data, err := read.ReadFile(in)
		if err != nil {
			v.Fail("source-unreadable", err.Error())
			continue
		}
		prefix := "warrant " + kind + " "
		want := map[string]bool{}
		for _, m := range warrantBlock.FindAllStringSubmatch(string(data), -1) {
			if m[1] == kind {
				want[prefix+m[2]] = true
			}
		}
		if len(want) == 0 {
			v.Fail("warrant-names", in+" has no "+kind+" block")
			continue
		}
		have := map[string]bool{}
		for _, test := range a.Tests {
			// A reported name is its suites and its own name, joined by " > ".
			leaf := test
			if at := strings.LastIndex(test, " > "); at >= 0 {
				leaf = test[at+len(" > "):]
			}
			if strings.HasPrefix(leaf, prefix) {
				have[leaf] = true
			}
		}
		for _, name := range oneSided(want, have) {
			v.Fail("warrant-names", "the file has it and no test does: "+name)
		}
		for _, name := range oneSided(have, want) {
			v.Fail("warrant-names", "a test has it and the file does not: "+name)
		}
	}
}

// oneSided lists what is in a and not in b.
func oneSided(a, b map[string]bool) []string {
	var out []string
	for name := range a {
		if !b[name] {
			out = append(out, name)
		}
	}
	sort.Strings(out)
	return out
}
