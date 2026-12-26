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
// Every block of the file must have its test, and every such test a block.  In
// the pilot gate a test may instead be named by base's copy of the file
// (kp.Action.PriorContracts), so that a block can be removed before its test
// is (KILN22 section 5.1).  The declared names already equal the names that ran
// (tap.go, judge.go), so comparing the declared ones is enough.
//
// The check fails closed.  A line that looks like a block's opening but cannot
// be read as one is a failure, not a line to skip, and so is a name used
// twice, on either side.  A header can also be disguised, by a character that
// does not show or one that only looks like a Latin letter.  So before any
// "--" a line that is not a comment may hold only printable ASCII, spaces and
// tabs.  A test called "warrant ..." stands for a block, so
// only an action that holds the file may have one.  Once any action of the
// package declares a Warrant file, "unit" and "property" must declare it too:
// dropping the input does not drop the check.
//
// What this does not show: that a test's body says what the block says.  Only
// a Warrant compiler could, and the TypeScript one cannot read the pilot's
// file (KILN22 section 14, Q7).

import (
	"errors"
	"regexp"
	"sort"
	"strconv"
	"strings"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

// warrantKinds maps an action to the kind of block its tests stand for.
var warrantKinds = map[string]string{"unit": "example", "property": "claim"}

var (
	// warrantOpening is anything that looks like a block's opening, in either
	// case, once the line is trimmed.
	warrantOpening = regexp.MustCompile(`(?i)^(example|claim)\b`)
	// warrantBlock is the one form of opening this check reads: indented, the
	// kind, the name and a colon, with nothing but a comment after it.
	warrantBlock = regexp.MustCompile(`^[ \t]+(example|claim)[ \t]+([A-Za-z0-9_]+)[ \t]*:[ \t]*(--.*)?$`)
)

const warrantSuffix = ".warrant"

// warrantShown is the most failures one list reports.  A file of thousands of
// bad lines says no more than its first fifty.
const warrantShown = 50

// failWarrant records the first warrantShown messages, in the order given, and
// counts the rest.  where says what the count is of.
func failWarrant(v *kp.Verdict, where string, messages []string) {
	for i, message := range messages {
		if i == warrantShown {
			v.Fail("warrant-names", where+": +"+strconv.Itoa(len(messages)-i)+" more")
			return
		}
		v.Fail("warrant-names", message)
	}
}

// hidden reports whether the part of a line before any comment holds a
// character other than printable ASCII or a tab.  A line that is a comment
// from its first character after spaces and tabs may hold anything.
func hidden(line string) bool {
	code, _, _ := strings.Cut(line, "--")
	if strings.HasPrefix(strings.TrimLeft(line, " \t"), "--") {
		return false
	}
	return strings.ContainsFunc(code, func(r rune) bool { return r != '\t' && (r < ' ' || r > '~') })
}

// packageWarrants are the Warrant files of a package, sorted: those any action
// declares and those among its own files.
func packageWarrants(actions []kp.Declared, files map[string]string) []string {
	seen := map[string]bool{}
	for _, d := range actions {
		for _, in := range d.Inputs {
			if strings.HasSuffix(in, warrantSuffix) {
				seen[in] = true
			}
		}
	}
	for name := range files {
		if strings.HasSuffix(name, warrantSuffix) {
			seen[name] = true
		}
	}
	return sortedKeys(seen)
}

// CoversContract reports whether the declared tests stand for every block of a
// Warrant contract: each "example" among unit's tests and each "claim" among
// property's.  The gate asks it of base's copy and of the head's (KILN22
// section 10.4), so it is told nothing but the bytes.
//
// The contract is read as lines of text; nothing in it is run.  An error means
// it cannot be read as a contract (a line that may be a block and cannot be
// parsed, a name used twice, no block at all), and the error says nothing of
// what the file holds.
func (Pack) CoversContract(contract []byte, declared map[string]kp.Declared) (bool, error) {
	covered, stated := true, 0
	for _, action := range sortedKeys(warrantKinds) {
		var read kp.Verdict
		read.Passed = true
		want := map[string]bool{}
		warrantBlocks(&read, "contract", string(contract), warrantKinds[action], want)
		if !read.Passed {
			return false, errors.New("the contract cannot be read")
		}
		have := warrantTests(declared[action].Tests)
		covered = covered && len(oneSided(want, have)) == 0
		stated += len(want)
	}
	if stated == 0 {
		return false, errors.New("the contract states no block")
	}
	return covered, nil
}

// warrantBlocks adds the names of one kind of block in a file to want.
func warrantBlocks(v *kp.Verdict, file, text, kind string, want map[string]bool) {
	text = strings.ReplaceAll(strings.ReplaceAll(text, "\r\n", "\n"), "\r", "\n")
	var bad []string // in the order of the file's lines
	for i, line := range strings.Split(text, "\n") {
		at := file + " line " + strconv.Itoa(i+1)
		if hidden(line) {
			bad = append(bad, at+" has a character outside a comment that is not printable ASCII, a space or a tab")
			continue
		}
		if !warrantOpening.MatchString(strings.TrimSpace(line)) {
			continue
		}
		m := warrantBlock.FindStringSubmatch(line)
		if m == nil {
			bad = append(bad, at+" looks like a block's opening and cannot be read as one")
			continue
		}
		if m[1] != kind {
			continue
		}
		name := "warrant " + kind + " " + m[2]
		if want[name] {
			bad = append(bad, at+": two blocks are named "+name)
		}
		want[name] = true
	}
	failWarrant(v, file, bad)
}

// warrantTests are the action's tests that claim to stand for a block: each
// leaf name starting "warrant ", with how many tests have it.
func warrantTests(tests []string) map[string]int {
	have := map[string]int{}
	for _, test := range tests {
		// A reported name is its suites and its own name, joined by " > ".
		leaf := test
		if at := strings.LastIndex(test, " > "); at >= 0 {
			leaf = test[at+len(" > "):]
		}
		if strings.HasPrefix(leaf, "warrant ") {
			have[leaf]++
		}
	}
	return have
}

func judgeWarrant(v *kp.Verdict, a kp.Action, read kp.Reader) {
	var files []string
	for _, in := range a.Inputs {
		if strings.HasSuffix(in, warrantSuffix) {
			files = append(files, in)
		}
	}
	kind, known := warrantKinds[a.Name]
	if known {
		for _, w := range a.PackageWarrants {
			if !contains(files, w) {
				v.Fail("warrant-names", "action "+a.Name+" must declare the package's Warrant file "+w)
			}
		}
	}
	have := warrantTests(a.Tests)
	if len(files) == 0 {
		var stray []string
		for _, name := range sortedKeys(have) {
			stray = append(stray, "a test is named for a block and the action declares no Warrant file: "+name)
		}
		failWarrant(v, "action "+a.Name, stray)
		return
	}
	if !known {
		v.Fail("warrant-names", "action "+a.Name+" declares a Warrant file but stands for none of its blocks")
		return
	}
	// The blocks of all the files together: a test may stand for any of them.
	want := map[string]bool{}
	// named are the blocks of want and of the prior copies: a test may stand
	// for any of them.
	named := map[string]bool{}
	for _, file := range files {
		data, err := read.ReadFile(file)
		if err != nil {
			v.Fail("source-unreadable", err.Error())
			return
		}
		own := map[string]bool{}
		warrantBlocks(v, file, string(data), kind, own)
		if len(own) == 0 {
			v.Fail("warrant-names", file+" has no "+kind+" block")
		}
		for _, name := range sortedKeys(own) {
			if want[name] {
				v.Fail("warrant-names", file+": two blocks are named "+name)
			}
			want[name], named[name] = true, true
		}
		if prior, ok := a.PriorContracts[file]; ok {
			earlier, its := kp.Verdict{Passed: true}, map[string]bool{}
			warrantBlocks(&earlier, file, string(prior), kind, its)
			if !earlier.Passed {
				v.Fail("warrant-names", file+": the base copy cannot be read")
			}
			for name := range its {
				named[name] = true
			}
		}
	}
	var wrong []string
	for _, name := range oneSided(want, have) {
		wrong = append(wrong, "the file has it and no test does: "+name)
	}
	for _, name := range oneSided(have, named) {
		wrong = append(wrong, "a test has it and the file has no such "+kind+": "+name)
	}
	for _, name := range sortedKeys(have) {
		if n := have[name]; n > 1 {
			wrong = append(wrong, strconv.Itoa(n)+" tests are named "+name)
		}
	}
	failWarrant(v, "action "+a.Name, wrong)
}

// oneSided lists the names in a that are not in b.
func oneSided[A, B any](a map[string]A, b map[string]B) []string {
	var out []string
	for name := range a {
		if _, ok := b[name]; !ok {
			out = append(out, name)
		}
	}
	sort.Strings(out)
	return out
}
