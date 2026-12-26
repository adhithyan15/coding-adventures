package pilotgate

import (
	"errors"
	"io"
	"path"
	"slices"
	"strings"
	"testing"

	kp "github.com/adhithyan15/coding-adventures/code/packages/go/kiln-plugin"
)

const (
	contractFile = "code/specs/contracts/lz77/lz77.warrant"
	declaredAs   = "../../../specs/contracts/lz77/lz77.warrant"
	// Two examples and nothing else, so that unit alone can stand for it.
	twoExamples = "warrant lz77 v1\n  example one:\n    f(1) == 1\n  example two:\n    f(2) == 2\n"
	oneExample  = "warrant lz77 v1\n  example one:\n    f(1) == 1\n"
)

// undeclared is the repository with no action declaring the contract, whatever
// the real declarations hold today.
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
	return tr
}

// contracted is the repository with a small contract that unit declares and
// has one test for each block of.
func contracted(t *testing.T, contract string, names ...string) tree {
	t.Helper()
	tr := undeclared(t)
	tr[contractFile] = contract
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
