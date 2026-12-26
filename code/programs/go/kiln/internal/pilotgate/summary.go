package pilotgate

// The job summary.  It is Markdown, and much of what goes into it (test names,
// file names, what a test printed in a failure) comes from the change under
// test, so every such line goes inside a fenced block with the fence
// characters and line breaks taken out: head text can be read there, but not
// rendered.

import (
	"sort"
	"strings"
)

const maxSummaryLines = 400

func plain(s string) string {
	s = strings.Map(func(r rune) rune {
		switch {
		case r == '`':
			return '\''
		case r < 0x20 || r == 0x7f || r == 0x2028 || r == 0x2029 || (r >= 0x202a && r <= 0x202e) || (r >= 0x2066 && r <= 0x2069):
			return ' '
		}
		return r
	}, s)
	if len(s) > 1000 {
		s = s[:1000] + " [truncated]"
	}
	return s
}

// Summary renders the report for the job page.
func Summary(r Report) string {
	var b strings.Builder
	lines := 0
	line := func(s string) {
		if lines < maxSummaryLines {
			b.WriteString(plain(s) + "\n")
		}
		if lines == maxSummaryLines {
			b.WriteString("(more lines are not shown)\n")
		}
		lines++
	}
	verdict := "FAILED"
	if r.Passed {
		verdict = "passed"
	}
	b.WriteString("## Kiln pilot (" + plain(r.OS) + "): " + verdict + "\n\n")
	if r.Bootstrap {
		b.WriteString("**BOOTSTRAP:** base `" + plain(r.Base) + "` has no gate, so this judge was built from the head commit `" +
			plain(r.Head) + "`. With an unmodified workflow it does not happen again once the gate is on the base branch (the guard that holds the workflow itself is slice 6).\n\n")
	} else {
		b.WriteString("Judge built from base commit `" + plain(r.Base) + "` (the first parent of `" + plain(r.Head) + "`).\n\n")
	}
	b.WriteString("Nothing is skipped: every action ran.\n\n```text\n")
	for _, f := range r.Failures {
		line("FAIL " + f.Code + ": " + f.Detail)
	}
	for _, p := range r.Packages {
		state := p.State
		if p.State != p.PreviousState {
			state = p.PreviousState + " -> " + p.State + " (state change)"
		}
		line(p.Name + ": " + state)
		line("  required actions: " + strings.Join(p.Required, ", "))
		if len(p.RemovedActions) > 0 {
			line("  removed actions: " + strings.Join(p.RemovedActions, ", "))
		}
		actions := make([]string, 0, len(p.RemovedTests))
		for a := range p.RemovedTests {
			actions = append(actions, a)
		}
		sort.Strings(actions)
		for _, a := range actions {
			for _, t := range p.RemovedTests[a] {
				line("  removed test (" + a + "): " + t)
			}
		}
		if p.Kiln != nil {
			for _, a := range p.Kiln.Actions {
				line("  action " + a.Name + ": " + a.Status + " (" + itoa(len(a.Tests)) + " tests)")
				for _, c := range a.Coverage {
					line("    coverage " + c.File + ": line/branch in hundredths " + pair(c))
				}
				for _, f := range a.Failures {
					line("    FAIL " + f.Code + ": " + f.Detail)
				}
			}
		}
		switch {
		case !p.Comparison.Ran:
			line("  comparison with BUILD: not run")
		case len(p.Comparison.Findings) == 0:
			line("  comparison with " + p.Comparison.BuildFile + ": equal")
		default:
			line("  comparison with " + p.Comparison.BuildFile + ": " + itoa(len(p.Comparison.Findings)) +
				" finding(s), which block the next state")
			for _, f := range p.Comparison.Findings {
				line("    " + f)
			}
		}
	}
	b.WriteString("```\n")
	return b.String()
}
