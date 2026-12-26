package guard

// # Messages: every sentence a person reads
//
// All human-readable text in this package is in this catalog. To reword a
// message, edit it here; to add a language, copy English() and replace the
// entries. Error() always uses English: error values are for programs and
// logs, and programs branch on Problem, never on text.

// English returns the default catalog, as a fresh copy each call.
func English() Messages {
	return Messages{
		Prefix: "diagnostics/guard: ",
		Problems: []string{
			ProblemNone:       "no problem",
			ProblemUnlistable: "a directory could not be listed",
			ProblemUnreadable: "a Go file could not be read",
			ProblemUnparsable: "a Go file could not be parsed",
			ProblemSymlink:    "a symlink is refused: the go tool compiles through it, the walk would not",
			ProblemDotImport:  "a dot import of the counted package is refused: its uses cannot be counted",
			ProblemLinkname:   "a //go:linkname directive is refused: it can reach a package without importing it",
			ProblemIrregular:  "an entry that is neither a regular file nor a directory is refused: the walk cannot see through it",
		},
	}
}
