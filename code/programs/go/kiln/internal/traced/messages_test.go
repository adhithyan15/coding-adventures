package traced

// The errors in messages.go replaced fmt.Errorf calls.  This test keeps the
// old calls, verbatim, and checks each new error is byte-for-byte the
// message fmt produced, for ordinary values and for the values where %q
// and strconv.Quote could plausibly differ (quotes, backslashes, control
// bytes, invalid UTF-8, non-ASCII).

import (
	"fmt"
	"testing"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/exechead"
	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/trace"
)

func TestMessagesMatchTheFmtOutput(t *testing.T) {
	values := []string{
		"", "/", "/repo", "relative/dir", "/a b/c", `/q"uote`, `/back\slash`,
		"/new\nline", "/tab\tx", "/nul\x00", "/bad\xffutf8", "/é/ü", "/\u2028sep",
	}
	type pair struct {
		name     string
		got, old string
	}
	var cases []pair
	cases = append(cases,
		pair{"no package", errNoPackageOrTrace.Error(), fmt.Errorf("traced: an action needs a package and at least one trace").Error()},
		pair{"no recipe", errNoRecipe.Error(), fmt.Errorf("traced: the expected recipe lines are required").Error()},
		pair{"nil trace", errNilTrace.Error(), fmt.Errorf("traced: nil trace").Error()},
		pair{"services", errMissingServices.Error(), fmt.Errorf("traced: Packages, Tree and FS are required").Error()},
	)
	for _, n := range [][2]int{{0, 0}, {1, 2}, {3, 1}, {-1, 7}, {1 << 40, 12}} {
		cases = append(cases, pair{"exec heads",
			errExecHeads(n[0], n[1]).Error(),
			fmt.Errorf("traced: ExecHeads must be empty or hold one entry per trace (%d, %d traces)", n[0], n[1]).Error()})
	}
	for _, v := range values {
		cases = append(cases,
			pair{"root " + v, errBadRoot(v).Error(),
				fmt.Errorf("traced: Root must be an absolute, clean path other than /, got %q", v).Error()},
			pair{"scrubbed " + v, errBadScrubbedDir(v).Error(),
				fmt.Errorf("traced: Home and Tmpdir must be empty or absolute and clean, got %q", v).Error()},
			pair{"not real " + v, errRootNotReal(v).Error(),
				fmt.Errorf("traced: %q is not a real directory (Root must be a resolved path)", v).Error()},
			pair{"scratch " + v, errBadScratch(v).Error(),
				fmt.Errorf("traced: a scratch directory must be an absolute, clean path other than /, got %q", v).Error()},
			pair{"in root " + v, errScrubbedInRoot(v).Error(),
				fmt.Errorf("traced: Home and Tmpdir must not be the checkout or inside it, got %q", v).Error()},
		)
		for _, w := range values {
			cases = append(cases, pair{"host root " + v + " " + w, errHostRootHidesScrubbed(v, w).Error(),
				fmt.Errorf("traced: host root %q equals or contains Home/Tmpdir %q", v, w).Error()})
		}
	}
	for _, c := range cases {
		if c.got != c.old {
			t.Errorf("%q:\n got %q\nwant %q", c.name, c.got, c.old)
		}
	}
}

// TestClassifyReturnsTheInputErrors checks Classify's Input checks are wired
// to the errors above, the nil-trace check included, which no other test
// reaches.
func TestClassifyReturnsTheInputErrors(t *testing.T) {
	h := newHarness(t)
	tr := ehTrace(1, shellEvent())
	for _, c := range []struct {
		name string
		in   Input
		want string
	}{
		{"no package", Input{Traces: []*trace.Trace{tr}, Recipe: []string{"step"}}, msgNoPackageOrTrace},
		{"no traces", Input{Package: "code/p/a", Recipe: []string{"step"}}, msgNoPackageOrTrace},
		{"no recipe", Input{Package: "code/p/a", Traces: []*trace.Trace{tr}}, msgNoRecipe},
		{"nil trace", Input{Package: "code/p/a", Traces: []*trace.Trace{tr, nil}, Recipe: []string{"step", "step"}}, msgNilTrace},
		{"exec heads", Input{Package: "code/p/a", Traces: []*trace.Trace{tr}, Recipe: []string{"step"},
			ExecHeads: []*exechead.File{nil, nil}}, errExecHeads(2, 1).Error()},
	} {
		rec, err := Classify(h.cfg, c.in)
		if rec != nil || err == nil || err.Error() != c.want {
			t.Errorf("%s: got (%v, %v), want the error %q", c.name, rec, err, c.want)
		}
	}
}
