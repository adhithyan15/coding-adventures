package policyfix

// # Messages: every sentence a person reads
//
// All human-readable text in this package is in this catalog. To reword a
// message, edit it here; to add a language, copy English() and replace the
// entries. Error() always uses English: error values are for programs and
// logs, and programs branch on Problem, never on text.
//
// The sentences name the step that failed and our own fixed file names.
// They never include the path that was tried or the cause's text: those are
// in the error's Fields and Err, for a caller that recovers the panic.

// English returns the default catalog, as a fresh copy each call.
func English() Messages {
	const hint = " (Lists must run from a source tree, not inside a sandbox or from a copied test binary)"
	return Messages{
		Prefix: "policyfix: ",
		Problems: []string{
			ProblemNone:                 "no problem",
			ProblemNoSourceTree:         "cannot locate the source tree" + hint,
			ProblemToolchainsUnreadable: "cannot read the real policy's toolchains.json" + hint,
			ProblemToolchainsInvalid:    "the real policy's toolchains.json is not a valid toolchain list",
			ProblemHostRootsUnreadable:  "cannot read the real policy's host-roots.json" + hint,
			ProblemHostRootsInvalid:     "the real policy's host-roots.json is not a valid host-roots policy",
		},
	}
}
