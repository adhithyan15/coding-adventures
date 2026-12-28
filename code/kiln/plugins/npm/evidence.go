package npm

// The evidence minimums of KILN22 sections 10.6 and 11 (slice 4b).
//
// A property that ran ten cases, or a fuzz campaign of ten calls, passes and
// shows almost nothing.  So a test states what it achieved by printing a line,
//
//	kiln-evidence <kind> <value> <full test name>
//
// which the runner turns into a "# " comment of its report, and Judge holds
// the value to a floor.  The floors are constants here, in a program built
// from the base commit, so a change cannot lower the ones that judge it.
//
//	action     who must print           records, and their floors
//	property   every declared test      cases >= 1,000
//	fuzz       every "fuzz target ..."  iterations >= 20,000, accepted >= 1,000,
//	                                    and one "code" record per error code
//
// The error codes a campaign must reach are read from the package's Warrant
// file, never from a list in a test.
//
// The records are printed by the head's own test code.  This stops a number or
// a list from being quietly lowered; it does not stop a test that prints a
// false number (KILN22 section 5.4: tests can be weakened in place).  So the
// floors are advisory, not a trust boundary, until base-built pbt and fuzz
// engines emit the records themselves (the tracked follow-up "engine-emitted
// evidence records", KILN22 section 11, slice 4b; due before slice 6).

import (
	"errors"
	"regexp"
	"slices"
	"strconv"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// The floors of section 10.6.  An owner file may raise one, never lower it.
const (
	minimumCases      = 1_000
	minimumIterations = 20_000
	minimumAccepted   = 1_000
)

const (
	evidenceMark = "# kiln-evidence"
	// targetPrefix starts the own name of a test that is a fuzz target.
	targetPrefix = "fuzz target "
	// maxCodes bounds the codes one Warrant file may state.
	maxCodes = 512
)

var (
	// evidenceLine is the one form of a record.  Twelve digits fit any count a
	// run can reach and cannot overflow.
	evidenceLine = regexp.MustCompile(`^# kiln-evidence (?:(cases|iterations|accepted) ([0-9]{1,12})|(code) ([A-Z0-9_]{1,64})) (.+)$`)
	// errorOpening is anything that looks like an error declaration.
	errorOpening = regexp.MustCompile(`(?i)^error\b`)
	// errorDeclaration is the one form of it this reads: all on one line.
	errorDeclaration = regexp.MustCompile(`^[ \t]+error[ \t]+[A-Za-z0-9_]+[ \t]*=((?:[ \t]*[A-Z0-9_]{1,64}[ \t]*\|)*[ \t]*[A-Z0-9_]{1,64})[ \t]*(?:--.*)?$`)
)

var errErrorSet = errors.New("an error declaration cannot be read")

// records is what a run stated: a count per (kind, test), and for each code the
// tests that reached it.
type records struct {
	counts map[[2]string]int
	codes  map[string]bool
}

// unescapeComment undoes the runner's backslash escapes in a comment line.
func unescapeComment(s string) string {
	var b strings.Builder
	for i := 0; i < len(s); i++ {
		if s[i] == '\\' && i+1 < len(s) {
			i++
		}
		b.WriteByte(s[i])
	}
	return b.String()
}

// ownName is a test's name without the suites around it.
func ownName(test string) string {
	if at := strings.LastIndex(test, nameJoin); at >= 0 {
		return test[at+len(nameJoin):]
	}
	return test
}

func isTarget(test string) bool { return strings.HasPrefix(ownName(test), targetPrefix) }

// readRecords collects the run's records.  It fails closed: a comment that
// starts like a record and is not one is a failure, not a line to skip, and so
// is a count stated twice, since the second could hide the first.
//
// accept says whether a test may print records in this action.
func readRecords(v *kp.Verdict, out string, accept func(test string) bool) records {
	got := records{counts: map[[2]string]int{}, codes: map[string]bool{}}
	var bad []string
	for _, line := range strings.Split(strings.ReplaceAll(out, "\r\n", "\n"), "\n") {
		line = strings.TrimLeft(line, " ")
		if !strings.HasPrefix(line, evidenceMark) {
			continue
		}
		m := evidenceLine.FindStringSubmatch(unescapeComment(line))
		if m == nil {
			bad = append(bad, "a line starts like a record and is not one: "+strconv.Quote(clip(line)))
			continue
		}
		test := m[5]
		if !accept(test) {
			bad = append(bad, "a record names a test that may not print one: "+strconv.Quote(clip(test)))
			continue
		}
		if m[3] != "" {
			got.codes[m[4]] = true
			continue
		}
		key := [2]string{m[1], test}
		if _, twice := got.counts[key]; twice {
			bad = append(bad, m[1]+" is stated twice for "+strconv.Quote(clip(test)))
			continue
		}
		// Twelve digits always parse.
		got.counts[key], _ = strconv.Atoi(m[2])
	}
	failList(v, "evidence-record", bad)
	return got
}

// failList records the first warrantShown messages and counts the rest, so
// that a test printing without end does not fill the report.
func failList(v *kp.Verdict, code string, messages []string) {
	for i, message := range messages {
		if i == warrantShown {
			v.Fail(code, "+"+strconv.Itoa(len(messages)-i)+" more")
			return
		}
		v.Fail(code, message)
	}
}

// floor holds one count of one test to the higher of the two floors.
func floor(v *kp.Verdict, got records, kind, test string, own, raised int) {
	n, stated := got.counts[[2]string{kind, test}]
	want := max(own, raised)
	switch {
	case !stated:
		v.Fail("evidence-missing", "no "+kind+" record for "+test)
	case n < want:
		v.Fail("evidence-below-floor", kind+" is "+strconv.Itoa(n)+", at least "+strconv.Itoa(want)+" for "+test)
	}
}

func judgeEvidence(v *kp.Verdict, a kp.Action, out string, read kp.Reader) {
	if a.Name != "fuzz" {
		var stray []string
		for _, test := range a.Tests {
			if isTarget(test) {
				stray = append(stray, "a fuzz target outside the fuzz action is not held to its floors: "+test)
			}
		}
		failList(v, "evidence-record", stray)
	}
	switch a.Name {
	case "property":
		got := readRecords(v, out, func(test string) bool { return contains(a.Tests, test) })
		for _, test := range a.Tests {
			floor(v, got, "cases", test, minimumCases, a.Floors.Cases)
		}
	case "fuzz":
		got := readRecords(v, out, func(test string) bool { return isTarget(test) && contains(a.Tests, test) })
		targets := 0
		for _, test := range a.Tests {
			if isTarget(test) {
				targets++
				floor(v, got, "iterations", test, minimumIterations, a.Floors.Iterations)
				floor(v, got, "accepted", test, minimumAccepted, a.Floors.Accepted)
			}
		}
		if targets == 0 {
			v.Fail("evidence-missing", `no declared test starts "`+targetPrefix+`"`)
		}
		judgeCodes(v, a.PackageWarrants, got.codes, read)
	}
}

// judgeCodes requires the codes reached to be exactly the ones the package's
// Warrant files state.  A package with no Warrant file states none, so a code
// reached there is unknown: a package that stopped declaring its file must not
// pass with nothing to compare against.
func judgeCodes(v *kp.Verdict, files []string, reached map[string]bool, read kp.Reader) {
	want := map[string]bool{}
	for _, file := range files {
		data, err := read.ReadFile(file)
		if err != nil {
			v.Fail("source-unreadable", err.Error())
			return
		}
		codes, err := errorCodes(string(data))
		if err != nil {
			v.Fail("contract-unreadable", file+": "+err.Error())
			return
		}
		for _, code := range codes {
			want[code] = true
		}
	}
	var missing, unknown []string
	for _, code := range oneSided(want, reached) {
		missing = append(missing, "no fuzz target reached "+clip(code))
	}
	for _, code := range oneSided(reached, want) {
		unknown = append(unknown, "the Warrant file states no code "+clip(code))
	}
	failList(v, "evidence-code-missing", missing)
	failList(v, "evidence-code-unknown", unknown)
}

// errorCodes reads the codes of a Warrant file's "error" declarations, sorted.
// Like the block names (warrant.go) the file is lines of text and nothing in it
// runs, and anything that may be a declaration and cannot be read as one is an
// error, so that no code is passed over.
func errorCodes(text string) ([]string, error) {
	text = strings.ReplaceAll(strings.ReplaceAll(text, "\r\n", "\n"), "\r", "\n")
	found := map[string]bool{}
	declared := false // the last line that was not blank or a comment
	for _, line := range strings.Split(text, "\n") {
		if hidden(line) {
			return nil, errErrorSet
		}
		code, _, _ := strings.Cut(line, "--")
		code = strings.TrimSpace(code)
		if code == "" {
			continue
		}
		// A declaration continued onto a second line would lose its codes.
		if declared && strings.HasPrefix(code, "|") {
			return nil, errErrorSet
		}
		declared = errorOpening.MatchString(code)
		if !declared {
			continue
		}
		m := errorDeclaration.FindStringSubmatch(line)
		if m == nil {
			return nil, errErrorSet
		}
		for _, name := range strings.Split(m[1], "|") {
			found[strings.TrimSpace(name)] = true
		}
		if len(found) > maxCodes {
			return nil, errErrorSet
		}
	}
	return sortedKeys(found), nil
}

// ContractErrors lists the error codes a Warrant contract states.  The gate
// asks it of base's copy and of the head's, so that a change cannot drop a code
// from what the fuzzer must reach.
func (Pack) ContractErrors(contract []byte) ([]string, error) {
	return errorCodes(string(contract))
}

// evidenceActions are the actions whose tests carry floors.
var evidenceActions = []string{"property", "fuzz"}

// targets counts the fuzz targets among a list of tests.
func targets(tests []string) int {
	n := 0
	for _, test := range tests {
		if isTarget(test) {
			n++
		}
	}
	return n
}

// EvidenceRemoved says what evidence base's declarations hold that head's no
// longer do.  The floors and the codes are judged only where they are declared,
// so removing the action, or a fuzz target, would drop them; the gate refuses
// both.  A removal is refused outright, however it is listed.  The same holds
// for a property: fewer of them than base has is refused.
//
// A count alone is not enough: a test moved to another action, with a
// placeholder put in its place, keeps the count and loses its floor.  So the
// names are held too (movedEvidence).
//
// What passes is a property or target replaced or renamed where it was, to a
// name the rules below do not match.  That is no stronger than weakening the
// test's body, which nothing here can see.
func (Pack) EvidenceRemoved(base, head map[string]kp.Declared) []string {
	var out []string
	for _, name := range evidenceActions {
		before, had := base[name]
		now, has := head[name]
		if had && (!has || now.Rule != before.Rule) {
			out = append(out, "the "+name+" action is removed, or is no longer the kind it was")
		}
	}
	if was, is := len(base["property"].Tests), len(head["property"].Tests); is < was {
		out = append(out, "property tests went from "+strconv.Itoa(was)+" to "+strconv.Itoa(is))
	}
	if was, is := targets(base["fuzz"].Tests), targets(head["fuzz"].Tests); is < was {
		out = append(out, "fuzz targets went from "+strconv.Itoa(was)+" to "+strconv.Itoa(is))
	}
	return append(out, movedEvidence(base, head)...)
}

// unmarked is a test's full name less the one targetPrefix that starts its own
// name, so that "fuzz > fuzz target x" and "fuzz > x" are the same test.
func unmarked(test string) string {
	own := ownName(test)
	return test[:len(test)-len(own)] + strings.TrimPrefix(own, targetPrefix)
}

// movedEvidence names each property test and fuzz target of base that head
// declares somewhere it has no floor:
//
//	base has it in       head has it in                       refused
//	property, "p"        any other action, "p"                 yes
//	fuzz, "fuzz target t" any other action, either spelling    yes
//	fuzz, "fuzz target t" fuzz, as plain "t"                   yes
//	fuzz, "fuzz target t" fuzz, still "fuzz target t"          no
//
// Names are compared exactly, suites and all.  Case is not folded here: the
// gate refuses a base test name that head no longer runs under that spelling.
//
// The rule asks only where head has the name, not whether base had it there
// too.  Excusing that would let one change copy a name to another action and
// the next one drop the original.  So these names are in one action only.
func movedEvidence(base, head map[string]kp.Declared) []string {
	var out []string
	actions := make([]string, 0, len(head))
	for action := range head {
		actions = append(actions, action)
	}
	slices.Sort(actions)
	for _, action := range actions {
		for _, test := range base["property"].Tests {
			if action != "property" && contains(head[action].Tests, test) {
				out = append(out, "the property test "+strconv.Quote(test)+" of the property action is in the "+action+" action")
			}
		}
		there := map[string]bool{}
		for _, test := range head[action].Tests {
			if action != "fuzz" || !isTarget(test) {
				there[unmarked(test)] = true
			}
		}
		for _, test := range base["fuzz"].Tests {
			if isTarget(test) && there[unmarked(test)] {
				where := "is in the " + action + " action"
				if action == "fuzz" {
					where = `is in the fuzz action without "` + targetPrefix + `"`
				}
				out = append(out, "the fuzz target "+strconv.Quote(test)+" of the fuzz action "+where)
			}
		}
	}
	return out
}
