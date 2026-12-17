package sourcecontrol

// # Stable tokens
//
// Every fixed string a machine reads lives here: the change-list format's
// keywords, the spelling of each Kind, and the codes for problems and
// outcomes that appear in log records.
//
// These are formats, not messages. They are never translated, and changing
// one is a breaking change that needs a new format version
// (kiln.change-list/2) or a new log schema. Sentences meant for a person
// live in messages.go instead, where they can be reworded or translated
// freely.

// ChangeListFormat is the first line of every change list.
const ChangeListFormat = "kiln.change-list/1"

// Change-list keywords.
const (
	listFromPrefix = "from "
	listToPrefix   = "to "
	listEverything = "everything"
	listSeparator  = " "
	listNewline    = "\n"
)

// Kind words, used in change lists and by Kind.String.
const (
	wordAdded    = "added"
	wordModified = "modified"
	wordDeleted  = "deleted"
)

// unknownCode spells any enum value outside its range.
const unknownCode = "unknown"

// Outcome codes, used by Outcome.String and in log records.
var outcomeCodes = [...]string{
	Answered:       "answered",
	NoProvider:     "no-provider",
	InvalidQuery:   "invalid-query",
	ProviderFailed: "provider-failed",
	TooLate:        "too-late",
	OverLimit:      "over-limit",
}

// Problem codes, used by Problem.String and in log records.
var problemCodes = [...]string{
	ProblemNone:                "none",
	ProblemInvalidLimits:       "invalid-limits",
	ProblemTooManyChanges:      "too-many-changes",
	ProblemUnknownKind:         "unknown-kind",
	ProblemEmptyPath:           "empty-path",
	ProblemPathTooLong:         "path-too-long",
	ProblemPathNotUTF8:         "path-not-utf8",
	ProblemAbsolutePath:        "absolute-path",
	ProblemControlCharacter:    "control-character",
	ProblemBackslash:           "backslash",
	ProblemColon:               "colon",
	ProblemEmptySegment:        "empty-segment",
	ProblemDotSegment:          "dot-segment",
	ProblemInvalidRevision:     "invalid-revision",
	ProblemIncompleteQuery:     "incomplete-query",
	ProblemInputTooLarge:       "input-too-large",
	ProblemMissingFinalNewline: "missing-final-newline",
	ProblemIncompleteHeader:    "incomplete-header",
	ProblemWrongFormat:         "wrong-format",
	ProblemBadFromLine:         "bad-from-line",
	ProblemBadToLine:           "bad-to-line",
	ProblemNotAChange:          "not-a-change",
	ProblemOutOfOrder:          "out-of-order",
	ProblemQueryMismatch:       "query-mismatch",
	ProblemNotPortable:         "not-portable",
}

// Windows device names. A path segment with one of these as its base name
// (before the first dot, trailing spaces ignored, any case) names a device,
// not a file, on Windows. Windows also accepts superscript digits.
var reservedNames = [...]string{
	"CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$",
	"COM0", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9",
	"LPT0", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
	"COM\u00b9", "COM\u00b2", "COM\u00b3", "LPT\u00b9", "LPT\u00b2", "LPT\u00b3",
}

// Characters Windows does not allow in a file name.
const windowsIllegal = `<>"|?*`

// Log record keys, used by RenderEvent.
const (
	keyOutcome       = "outcome="
	keyProblem       = "problem="
	keyChanges       = "changes="
	keyProviderError = "provider-error=yes"
)
