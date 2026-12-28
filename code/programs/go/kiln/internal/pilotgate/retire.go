package pilotgate

// Lifting `retire-unproven` (KILN22 section 11, slice 5b).
//
// Two jobs judge a change that retires a package, both built from base, and
// "CI gate" needs both:
//
//	kiln-pilot     validates the whole change; cannot read the history, so it
//	               asks only that the history job is wired to judge it
//	kiln-history   reads the history and decides
//
// Both reach the rule through [Input.Retirement], which answers for one
// package.  A nil Retirement refuses: forgetting to wire it must not allow
// anything.

import (
	"errors"
	"strings"
)

// DeferToHistoryJob is the Retirement of the job that cannot read the
// history: yes only if head's ci.yml and the workflow it calls wire the job
// that can, exactly.
func DeferToHistoryJob(head Tree) func(string) error {
	return func(string) error {
		text, err := read(head, ciWorkflow, maxWorkflow)
		if err != nil {
			return errors.New(ciWorkflow + " cannot be read")
		}
		if wrong := append(checkHistoryWiring(jobBlocks(string(text))), checkHistoryFile(head)...); len(wrong) > 0 {
			return errors.New("nothing would read the history: " + wrong[0])
		}
		return nil
	}
}

// retireRule is rule 3's last part: a move to retired needs the history's
// word, and may not edit the workflows that ask for it.  A package already
// retired at base is not moving, and passes.
func retireRule(v *Validation, p PackagePlan, in Input) {
	if p.State != Retired || p.PreviousState == Retired {
		return
	}
	for _, f := range in.Changed {
		if strings.HasPrefix(strings.ToLower(f), ".github/") {
			v.fail("retire-with-workflow-change", p.Name+" cannot move to retired in a change that also edits "+f)
			return
		}
	}
	err := errors.New("nothing here can show the clean comparisons section 8.1 requires")
	if in.Retirement != nil {
		err = in.Retirement(p.Name)
	}
	if err != nil {
		v.fail("retire-unproven", p.Name+" cannot move to retired: "+err.Error())
	}
}

// Retirements is what the history job does: it finds the packages the change
// moves to retired and holds each to in.Retirement, with the same rules as
// [Validate].  It returns their names.  It reads the markers alone, so the job
// needs none of the packages' own files.
func Retirements(in Input) ([]string, Validation, error) {
	var v Validation
	head, base, err := bothMarkers(in)
	if err != nil {
		return nil, v, err
	}
	var moving []string
	for _, name := range sortedKeys(head) {
		p := PackagePlan{Name: name, State: head[name].State, PreviousState: Legacy}
		if b, ok := base[name]; ok {
			p.PreviousState = b.State
		}
		if p.State != Retired || p.PreviousState == Retired {
			continue
		}
		moving = append(moving, name)
		// A jump is refused before any history is asked for.
		if p.PreviousState != Native {
			v.fail("state-jump", name+" moves from "+p.PreviousState+" to retired; only a native package can")
			continue
		}
		retireRule(&v, p, in)
	}
	return moving, v, nil
}

func bothMarkers(in Input) (head, base map[string]Marker, err error) {
	for _, side := range []struct {
		name string
		tree Tree
		to   *map[string]Marker
	}{{"head", in.Head, &head}, {"base", in.Base, &base}} {
		files, err := side.tree.Files("", nil)
		if err != nil {
			return nil, nil, err
		}
		if *side.to, err = markers(side.tree, files); err != nil {
			return nil, nil, errors.New(side.name + ": " + err.Error())
		}
	}
	return head, base, nil
}
