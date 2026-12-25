package npm

import (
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
