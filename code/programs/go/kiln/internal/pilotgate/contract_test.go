package pilotgate

import (
	"errors"
	"io"
	"path"
	"slices"
	"strings"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/kiln/plugins/npm"
	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const (
	contractFile = "code/specs/contracts/lz77/lz77.warrant"
	declaredAs   = "../../../specs/contracts/lz77/lz77.warrant"
	// Two examples and nothing else, so that unit alone can stand for it.
	twoExamples = "warrant lz77 v1\n  example one:\n    f(1) == 1\n  example two:\n    f(2) == 2\n"
	oneExample  = "warrant lz77 v1\n  example one:\n    f(1) == 1\n"
)

// undeclared is the repository with no action declaring the contract, and no
// test of unit named for a block, whatever the real declarations hold today.
func undeclared(t *testing.T) tree {
	t.Helper()
	tr := repository(t)
	for key, value := range state(t, tr).Values {
		action, ok := strings.CutPrefix(key, "@actions:action:")
		if !ok || value == nil || !slices.Contains(value.(map[string]any)["inputs"].([]any), any(declaredAs)) {
			continue
		}
		redeclare(t, tr, action, func(value map[string]any) {
			value["inputs"] = slices.DeleteFunc(value["inputs"].([]any), func(x any) bool { return x == declaredAs })
		})
	}
	redeclare(t, tr, "unit", func(value map[string]any) {
		value["tests"] = slices.DeleteFunc(value["tests"].([]any), func(x any) bool {
			return strings.Contains(x.(string), "warrant ")
		})
	})
	return tr
}

// contracted is the repository with a small contract that unit and property
// declare and unit has one test for each block of.
func contracted(t *testing.T, contract string, names ...string) tree {
	t.Helper()
	tr := undeclared(t)
	tr[contractFile] = contract
	redeclare(t, tr, "property", func(value map[string]any) {
		value["inputs"] = append(value["inputs"].([]any), declaredAs)
	})
	redeclare(t, tr, "unit", func(value map[string]any) {
		value["inputs"] = append(value["inputs"].([]any), declaredAs)
		for _, name := range names {
			value["tests"] = append(value["tests"].([]any), "contract > warrant example "+name)
		}
	})
	return tr
}

// dropTest removes a test from unit, saying so, as rule 8 asks.
func dropTest(t *testing.T, tr tree, name string) {
	t.Helper()
	redeclare(t, tr, "unit", func(value map[string]any) {
		test := "contract > warrant example " + name
		value["tests"] = slices.DeleteFunc(value["tests"].([]any), func(x any) bool { return x == test })
		value["removed_tests"] = append(value["removed_tests"].([]any), test)
	})
}

func TestAContractWithItsTestsPasses(t *testing.T) {
	base := contracted(t, twoExamples, "one", "two")
	v := validate(t, base.clone(), base)
	if len(v.Failures) != 0 {
		t.Fatal(v.Failures)
	}
	// New at head: base has no declaration of it, and may not have the file.
	bare := undeclared(t)
	delete(bare, contractFile)
	if v := validate(t, base.clone(), bare); len(v.Failures) != 0 {
		t.Fatal(v.Failures)
	}
}

// CWE-693 (protection mechanism failure): a change that weakens its own
// contract.  Only base's copy still names the block.
func TestCWE693_ABlockRemovedWithItsTestIsRefused(t *testing.T) {
	base := contracted(t, twoExamples, "one", "two")
	head := base.clone()
	head[contractFile] = oneExample
	dropTest(t, head, "two")
	refused(t, validate(t, head, base), "contract-untested", "the base copy")
	// The same, with the contract no longer declared at all.
	redeclare(t, head, "unit", func(value map[string]any) {
		value["inputs"] = slices.DeleteFunc(value["inputs"].([]any), func(x any) bool { return x == declaredAs })
	})
	refused(t, validate(t, head, base), "contract-untested", "the base copy")
}

// CWE-693: a contract change that lands without the tests to meet it.  Only
// the head's copy names the block.
func TestCWE693_ABlockAddedWithoutATestIsRefused(t *testing.T) {
	base := contracted(t, oneExample, "one")
	head := base.clone()
	head[contractFile] = twoExamples
	v := validate(t, head, base)
	refused(t, v, "contract-untested", "the head copy")
	if strings.Contains(codes(v.Failures), "contract-unreadable") {
		t.Error(v.Failures)
	}
	// A claim is met only by property's tests, and none is named for this one.
	head[contractFile] = oneExample + "  claim no_test_has_this:\n    true\n"
	refused(t, validate(t, head, base), "contract-untested", "the head copy")
}

// A diagnostic is fixed text: nothing a contract holds reaches the log.
func TestAContractThatCannotBeReadIsRefused(t *testing.T) {
	base := contracted(t, oneExample, "one")
	for _, text := range []string{"", "warrant lz77 v1\n", oneExample + "example secret_name:\n",
		oneExample + oneExample[len("warrant lz77 v1\n"):]} {
		head := base.clone()
		head[contractFile] = text
		v := validate(t, head, base)
		refused(t, v, "contract-unreadable", "the head copy")
		for _, f := range v.Failures {
			if strings.Contains(f.Detail, "secret_name") {
				t.Error(f.Detail)
			}
		}
	}
}

// linked is a tree in which one tracked path is a link: listed, and refused by
// Open, as the real tree's reader refuses it.
type linked struct {
	tree
	link string
}

func (l linked) Open(name string) (io.ReadCloser, error) {
	if name == l.link {
		return nil, errors.New("a link is not opened")
	}
	return l.tree.Open(name)
}

// throughDirectoryLink is a tree in which the contract's directory is a link:
// the listing names the link, and a read goes through it, as a read of the real
// tree does when the link stays inside the checkout.
type throughDirectoryLink struct{ tree }

func (l throughDirectoryLink) Files(root string, patterns []string) ([]string, error) {
	files, err := l.tree.Files(root, patterns)
	for i, f := range files {
		if f == contractFile {
			files[i] = path.Dir(contractFile)
		}
	}
	return files, err
}

// CWE-59 (link following): a link or a directory where the contract should be.
func TestCWE59_ALinkOrADirectoryAtTheContractIsRefused(t *testing.T) {
	base := contracted(t, oneExample, "one")

	in := input(nil, base)
	in.Head = linked{base.clone(), contractFile}
	v, err := Validate(in)
	if err != nil {
		t.Fatal(err)
	}
	refused(t, v, "contract-unreadable", "the head copy")

	in = input(base.clone(), nil)
	in.Base = linked{base, contractFile}
	// Planning base refuses the link first; the contract rule is asked alone.
	var direct Validation
	got, err := inspect(in.Packs, base, "typescript/lz77")
	if err != nil {
		t.Fatal(err)
	}
	contractRules(&direct, "typescript/lz77", in, got, got)
	refused(t, direct, "contract-unreadable", "the base copy")

	// A link standing for the contract's directory: the bytes can be read, and
	// no file is tracked at the path itself.
	direct = Validation{}
	in = input(nil, base)
	in.Head = throughDirectoryLink{base.clone()}
	contractRules(&direct, "typescript/lz77", in, got, got)
	refused(t, direct, "contract-unreadable", "the head copy of the contract is not a tracked file")

	// A directory where the file should be.
	head := base.clone()
	head[contractFile+"/x.warrant"] = head[contractFile]
	delete(head, contractFile)
	direct = Validation{}
	contractRules(&direct, "typescript/lz77", input(head, base), got, got)
	refused(t, direct, "contract-unreadable", "the head copy")
	if v := validate(t, head, base); len(v.Failures) == 0 {
		t.Error("a directory passed")
	}
}

// CWE-22 (path traversal): only the package's own contract, spelled exactly,
// and only as an input.
func TestCWE22_AnyOtherPathUnderContractsIsRefused(t *testing.T) {
	const other = "../../../specs/contracts/"
	for _, rel := range []string{other + "lz77/README.md", other + "lz77/other.warrant",
		other + "host-report/host-report.warrant", other + "lz77.warrant",
		"../../../specs/contracts/lz77/sub/lz77.warrant"} {
		head := repository(t)
		head["code/specs"+strings.TrimPrefix(rel, "../../../specs")] = oneExample
		redeclare(t, head, "unit", func(value map[string]any) {
			value["inputs"] = append(value["inputs"].([]any), rel)
		})
		refused(t, validate(t, head, repository(t)), "input-outside-judge", rel)
	}
	got, err := inspect(input(nil, nil).Packs, repository(t), "typescript/lz77")
	if err != nil {
		t.Fatal(err)
	}
	prefixes := JudgeSources(input(nil, nil).Packs)
	for label, c := range map[string]struct {
		action  string
		asInput bool
		refused bool
	}{"an input": {"unit", true, false}, "an output": {"unit", false, true}, "a dep action": {"dep:x", true, true}} {
		d := got.Declared["unit"]
		if c.asInput {
			d.Inputs, d.Outputs = []string{declaredAs}, nil
		} else {
			d.Inputs, d.Outputs = nil, []string{declaredAs}
		}
		one := got
		one.Declared = map[string]kp.Declared{c.action: d}
		var v Validation
		stagedRules(&v, "typescript/lz77", prefixes, one)
		if (len(v.Failures) > 0) != c.refused {
			t.Error(label, v.Failures)
		}
	}
}

// judged is what validation says of the change, and then what the real pack's
// name check says of unit, with the head's copy of the contract to read and the
// head's retired names, as a run of the head's tree has them.
func judged(t *testing.T, head, base tree) []kp.Failure {
	t.Helper()
	v := validate(t, head, base)
	out := v.Failures
	got, err := inspect(input(nil, nil).Packs, head, "typescript/lz77")
	if err != nil {
		t.Fatal(err)
	}
	marker, err := parseMarker(markerAt, []byte(head[markerAt]))
	if err != nil {
		t.Fatal(err)
	}
	verdict, err := npm.New().Judge(kp.Action{Name: "unit", Rule: got.Declared["unit"].Rule, Tests: got.Declared["unit"].Tests,
		Inputs: []string{declaredAs}, RetiredTests: marker.RetiredTests},
		kp.TestRunResult{}, contractOnly{head}, contractOnly{head})
	if err != nil {
		t.Fatal(err)
	}
	// The rest of the judge has no run to look at here; only the names matter.
	for _, f := range verdict.Failures {
		if f.Code == "warrant-names" {
			out = append(out, f)
		}
	}
	return out
}

// contractOnly serves the head's contract to the judge.
type contractOnly struct{ head tree }

func (c contractOnly) ReadFile(name string) ([]byte, error) {
	if name != declaredAs {
		return nil, errors.New("not the contract")
	}
	return []byte(c.head[contractFile]), nil
}

func (contractOnly) Glob(string) ([]string, error) { return nil, nil }

func (contractOnly) List(string) ([]kp.Entry, error) { return nil, nil }

// retiredName is a fixture test's declared name, as a marker retires it.
func retiredName(name string) string { return "contract > warrant example " + name }

// retire lists the fixture test of a block in the marker.
func retire(t *testing.T, tr tree, name string) {
	t.Helper()
	tr.edit(t, markerAt, `"removed_actions":[]`, `"removed_actions":[],"retired_tests":["`+retiredName(name)+`"]`)
}

// unretire takes the list out again.
func unretire(t *testing.T, tr tree, name string) {
	t.Helper()
	tr.edit(t, markerAt, `,"retired_tests":["`+retiredName(name)+`"]`, "")
}

// Removing a block takes two changes: the contract with the name retired, then
// the test with the entry.  Each passes, and so does every change between them
// (KILN22 section 5.1).
func TestABlockIsRemovedInTwoSteps(t *testing.T) {
	start := contracted(t, twoExamples, "one", "two")

	step1 := start.clone()
	step1[contractFile] = oneExample
	// Without the entry, the leftover test stands for nothing.
	if got := codes(judged(t, step1, start)); got != "warrant-names" {
		t.Error("step 1 without retired_tests:", got)
	}
	retire(t, step1, "two")
	if f := judged(t, step1, start); len(f) != 0 {
		t.Fatal("step 1:", f)
	}
	// Between the steps: step 1 is on main and a change touches neither.
	unrelated := step1.clone()
	unrelated[lz77+"/README.md"] += "\n"
	if f := judged(t, unrelated, step1); len(f) != 0 {
		t.Fatal("inside the window:", f)
	}
	step2 := step1.clone()
	dropTest(t, step2, "two")
	// The entry may outlive its test, and is reported.
	if f := judged(t, step2, step1); len(f) != 0 {
		t.Fatal("step 2, entry kept:", f)
	}
	stale := validate(t, step2, step1).Packages[0].StaleRetired
	if len(stale) != 1 || stale[0] != retiredName("two") {
		t.Error("stale:", stale)
	}
	if stale := validate(t, step1, start).Packages[0].StaleRetired; len(stale) != 0 {
		t.Error("an entry with its test is not stale:", stale)
	}
	unretire(t, step2, "two")
	if f := judged(t, step2, step1); len(f) != 0 {
		t.Fatal("step 2:", f)
	}
	// All at once: base's copy still requires the old name, retired or not.
	for _, keep := range []bool{true, false} {
		both := start.clone()
		both[contractFile] = oneExample
		dropTest(t, both, "two")
		if keep {
			retire(t, both, "two")
		}
		if got := codes(judged(t, both, start)); got != "contract-untested" {
			t.Error("one change removed a block and its test:", got)
		}
	}
}

// Retiring a name requires nothing and excuses no block still stated.
func TestCWE693_ARetiredNameDoesNotExcuseABlock(t *testing.T) {
	base := contracted(t, twoExamples, "one", "two")
	head := base.clone()
	dropTest(t, head, "two")
	retire(t, head, "two")
	refused(t, validate(t, head, base), "contract-untested", "the head copy")
}

// A rename is the new block with its test, then the two-step removal of the old.
func TestABlockIsRenamedByAddingThenRemoving(t *testing.T) {
	const added = twoExamples + "  example three:\n    f(3) == 3\n"
	const renamed = oneExample + "  example three:\n    f(3) == 3\n"
	start := contracted(t, twoExamples, "one", "two")

	add := start.clone()
	add[contractFile] = added
	redeclare(t, add, "unit", func(value map[string]any) {
		value["tests"] = append(value["tests"].([]any), retiredName("three"))
	})
	drop := add.clone()
	drop[contractFile] = renamed
	retire(t, drop, "two")
	tidy := drop.clone()
	dropTest(t, tidy, "two")
	unretire(t, tidy, "two")
	for i, step := range [][2]tree{{add, start}, {drop, add}, {tidy, drop}} {
		if f := judged(t, step[0], step[1]); len(f) != 0 {
			t.Error("step", i+1, f)
		}
	}
}

func TestAnInvalidRetiredListIsRefused(t *testing.T) {
	for _, value := range []string{`null`, `"a"`, `[1]`, `[""]`, `["a","a"]`, `["a\nb"]`} {
		head := repository(t)
		head.edit(t, markerAt, `"removed_actions":[]`, `"removed_actions":[],"retired_tests":`+value)
		v := validate(t, head, repository(t))
		refused(t, v, "marker-invalid", "retired_tests is not a list of distinct test names")
	}
	head := repository(t)
	head.edit(t, markerAt, `"removed_actions":[]`, `"removed_actions":[],"Retired_Tests":[]`)
	refused(t, validate(t, head, repository(t)), "marker-invalid", "an unknown field")
}

// CWE-178 and CWE-59: a second spelling of a marked package's contract, which a
// case-insensitive file system puts where the contract is.
func TestCWE178_AnotherSpellingOfAContractPathIsRefused(t *testing.T) {
	const at = "code/specs/contracts/"
	for _, name := range []string{
		at + "LZ77/lz77.warrant",
		at + "lz77/LZ77.warrant",
		"code/specs/Contracts/lz77/lz77.warrant",
		at + "lz77/lz77.warrant.",
		at + "lz77 /lz77.warrant",
		at + "lz77/LZ77~1.WAR",
		at + "LZ77~1/x",
		"code/specs/contra~1/lz77/lz77.warrant",
		at + "Lz77",
		at + "LZ77/LZ77.warrant/x",
	} {
		head := repository(t)
		head[name] = ""
		refused(t, validate(t, head, repository(t), name), "judge-path-alias", name+" is another spelling")
	}
	if got := contractAliases([]string{contractFile, at + "lz77/README.md", at + "lz77/lz77.warrant.bak",
		at + "lz77-x/lz77.warrant", at + "other/other.warrant", "code/x~y", "a~b"}, contractFile); len(got) != 0 {
		t.Error(got)
	}
}
