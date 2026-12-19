package sourcecontrol

// # Messages: every sentence a person reads
//
// All human-readable text in this package is in this file, in one catalog.
// Nothing else in the package spells out a sentence. To reword a message,
// edit it here. To add a language, write another catalog with the same
// shape, for example:
//
//	func French() Messages {
//		m := English()
//		m.Problems[ProblemOutOfOrder] = "les changements ne sont pas triés"
//		...
//		return m
//	}
//
// The composer then passes that catalog wherever it shows text to a person
// (m.Problem(p), m.Outcome(o)). Error() always uses English, because error
// values are for programs and logs; a translated interface should translate
// Problem codes through its own catalog rather than parse Error() text.
//
// MessagesComplete reports whether a catalog has a sentence for every
// problem and outcome. A test checks it for English; a composer can check it
// for any catalog it loads.

// Messages is a catalog of sentences, indexed by Problem and Outcome.
type Messages struct {
	// Prefix is put before every problem sentence, to say where it came from.
	Prefix   string
	Problems [problemEnd]string
	Outcomes [outcomeEnd]string
}

// English returns the default catalog. It returns a fresh copy each time, so
// a composer can start from it and change entries safely.
func English() Messages {
	return Messages{
		Prefix: "source-control: ",
		Problems: [problemEnd]string{
			ProblemNone:                "no problem",
			ProblemInvalidLimits:       "a limit is zero or negative",
			ProblemTooManyChanges:      "the answer has more changes than the limit allows",
			ProblemUnknownKind:         "a change has an unknown kind",
			ProblemEmptyPath:           "a path is empty",
			ProblemPathTooLong:         "a path is longer than the limit allows",
			ProblemPathNotUTF8:         "a path is not valid UTF-8",
			ProblemAbsolutePath:        "a path is absolute",
			ProblemControlCharacter:    "a path contains a control character",
			ProblemBackslash:           "a path contains a backslash",
			ProblemColon:               "a path contains a colon",
			ProblemEmptySegment:        "a path has an empty segment",
			ProblemDotSegment:          "a path has a . or .. segment",
			ProblemInvalidRevision:     "a revision is empty, too long, or contains whitespace",
			ProblemIncompleteQuery:     "the query is missing a revision",
			ProblemInputTooLarge:       "the input is larger than the limit allows",
			ProblemMissingFinalNewline: "the change list does not end with a newline",
			ProblemIncompleteHeader:    "the change list header is incomplete",
			ProblemWrongFormat:         "the change list does not start with the expected format line",
			ProblemBadFromLine:         "the change list's from line is malformed",
			ProblemBadToLine:           "the change list's to line is malformed",
			ProblemNotAChange:          "a change list line is not a change",
			ProblemOutOfOrder:          "change list paths are out of order or repeated",
			ProblemQueryMismatch:       "the change list answers a different query",
			ProblemNotPortable:         "a path could name a different file on another operating system",
		},
		Outcomes: [outcomeEnd]string{
			Answered:       "the provider's answer was used",
			NoProvider:     "no provider was configured, so everything is treated as changed",
			InvalidQuery:   "the query was incomplete, so everything is treated as changed",
			ProviderFailed: "the provider failed, so everything is treated as changed",
			TooLate:        "the answer arrived after the deadline, so everything is treated as changed",
			OverLimit:      "the answer exceeded a limit, so everything is treated as changed",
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

// Outcome returns the sentence for o.
func (m Messages) Outcome(o Outcome) string {
	if o < outcomeEnd {
		return m.Outcomes[o]
	}
	return unknownCode
}

// MessagesComplete reports whether every problem and outcome has a sentence.
func MessagesComplete(m Messages) bool {
	for _, s := range m.Problems {
		if s == "" {
			return false
		}
	}
	for _, s := range m.Outcomes {
		if s == "" {
			return false
		}
	}
	return true
}
