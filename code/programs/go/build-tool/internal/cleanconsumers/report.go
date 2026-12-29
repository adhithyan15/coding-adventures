package cleanconsumers

import (
	"strconv"
	"strings"
	"unicode"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/entrychange"
)

// Report is everything one run has to say.
type Report struct {
	Mode       string // one line: how consumers were chosen
	Triggers   []entrychange.Trigger
	Selection  Selection
	Results    []Result
	Baseline   bool   // a base checkout classified the failures
	Executed   bool   // false for a selection-only (-dry-run) run
	Incomplete string // why the run could not finish, or ""
}

// ExitCode is the run's verdict.
//
//	0  no new failure, or nothing triggered
//	1  at least one new failure
//	2  undecidable: the run could not finish
func (r Report) ExitCode() int {
	if r.Incomplete != "" {
		return 2
	}
	for _, result := range r.Results {
		if result.Outcome == NewFailure {
			return 1
		}
	}
	return 0
}

// code renders repository text as an inline code span it cannot break out
// of: names and paths come from the change under test.
func code(s string) string {
	s = strings.Map(func(c rune) rune {
		if c == '`' || !unicode.IsPrint(c) {
			return '?'
		}
		return c
	}, s)
	return "`" + s + "`"
}

func list(b *strings.Builder, title string, names []string) {
	if len(names) == 0 {
		return
	}
	b.WriteString("\n### " + title + " (" + strconv.Itoa(len(names)) + ")\n\n")
	for _, name := range names {
		b.WriteString("- " + code(name) + "\n")
	}
}

// Markdown renders the report.
func (r Report) Markdown() string {
	var b strings.Builder
	b.WriteString(msgTitle + r.Mode + "\n")
	if r.Incomplete != "" {
		b.WriteString("\n" + msgUndecided + code(r.Incomplete) + "\n")
	}
	if len(r.Triggers) > 0 {
		b.WriteString("\n" + msgTriggers + "\n\n")
		for _, t := range r.Triggers {
			reasons := make([]string, len(t.Reasons))
			for i, reason := range t.Reasons {
				reasons[i] = code(reason)
			}
			b.WriteString("- " + code(t.Package) + ": " + strings.Join(reasons, ", ") + "\n")
		}
	}
	verb, count := msgRan, len(r.Results)
	if !r.Executed {
		verb, count = msgSelectedOnly, len(r.Selection.Selected)
	}
	b.WriteString("\n" + verb + strconv.Itoa(count) + msgOf + strconv.Itoa(len(r.Selection.Candidates)) + msgConsumers + "\n")

	byOutcome := map[Outcome][]string{}
	for _, result := range r.Results {
		name := result.Name
		if result.Failed != "" && result.Failed != result.Name {
			name += msgPrerequisite + result.Failed + msgFailedSuffix
		}
		byOutcome[result.Outcome] = append(byOutcome[result.Outcome], name)
	}
	newTitle := msgNewFailures
	if !r.Baseline {
		newTitle = msgNoBaseline
	}
	list(&b, newTitle, byOutcome[NewFailure])
	list(&b, msgPreExisting, byOutcome[PreExisting])
	list(&b, msgPassedOnRetry, byOutcome[PassedOnRetry])
	if !r.Executed {
		list(&b, msgSelected, r.Selection.Selected)
	}
	list(&b, msgNotSampled, r.Selection.Unsampled)
	return b.String()
}
