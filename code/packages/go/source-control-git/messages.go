package gitadapter

// # Messages: every sentence a person reads
//
// All human-readable text in this package is in this catalog. To reword a
// message, edit it here; to add a language, copy English() and replace the
// entries, then show text through that catalog. Error() always uses
// English: error values are for programs and logs, and programs should
// branch on Problem, never on text.

// Messages is a catalog of sentences, indexed by Problem.
type Messages struct {
	Prefix   string
	Problems [problemEnd]string
}

// English returns the default catalog, as a fresh copy.
func English() Messages {
	return Messages{
		Prefix: "source-control-git: ",
		Problems: [problemEnd]string{
			ProblemNone:              "no problem",
			ProblemInvalidConfig:     "the adapter is missing a runner, has invalid limits, or has a relative program or repository path",
			ProblemInvalidRevision:   "a revision is not one git can be asked about safely",
			ProblemIncompleteQuery:   "the query is missing a revision",
			ProblemRunFailed:         "git could not be run",
			ProblemNonZeroExit:       "git reported a failure",
			ProblemOutputTooLarge:    "git printed more than the limit allows",
			ProblemMalformedOutput:   "git's output was not in the expected form",
			ProblemUnsupportedStatus: "git reported a status the adapter does not accept",
			ProblemPathRefused:       "git reported a path the port refuses",
			ProblemShallowRepository: "the repository is shallow, so git could miss changes that were committed",
		},
	}
}

// Problem returns the sentence for p, with the catalog's prefix.
func (m Messages) Problem(p Problem) string {
	if p < problemEnd {
		return m.Prefix + m.Problems[p]
	}
	return m.Prefix + unknownCode
}

// MessagesComplete reports whether every problem has a sentence.
func MessagesComplete(m Messages) bool {
	for _, s := range m.Problems {
		if s == "" {
			return false
		}
	}
	return true
}
