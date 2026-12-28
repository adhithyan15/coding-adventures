package starlarkinterpreter

import (
	"testing"

	starlarkvm "github.com/adhithyan15/coding-adventures/code/packages/go/starlark-vm"
)

// The module cache is keyed by the label, so one file must have one spelling:
// otherwise it is evaluated twice, and a cycle through two spellings is found
// late.
func TestLoadLabelsMustBeClean(t *testing.T) {
	resolved := 0
	interp := NewInterpreter(WithFileResolver(func(string) (string, error) {
		resolved++
		return "v = 1\n", nil
	}))
	for _, label := range []string{"./a.star", "d//a.star", "d/../a.star", "d/./a.star", "a.star/", "", `d\\a.star`} {
		wantError(t, interp, "load(\""+label+"\", \"v\")\n", starlarkvm.RuntimeError, "not a clean path")
	}
	if resolved != 0 {
		t.Errorf("the resolver was asked %d times", resolved)
	}
}
