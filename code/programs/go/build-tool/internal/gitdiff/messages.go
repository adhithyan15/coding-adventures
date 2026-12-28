package gitdiff

import "strconv"

// # Messages: every sentence a person reads
//
// The sentences change detection writes live here, in one catalog, so they
// can be reworded or translated without touching the logic (issue #21842,
// following go/source-control's KILN19 §5 pattern). Programs branch on
// DiffError.Outcome and errors.Is, never on this text.
//
// To translate, copy English() and replace its entries; MessagesComplete
// reports a catalog with a gap.

// Messages is the package's catalog.
type Messages struct {
	// DiffFailed starts a DiffError's text; the quoted base follows it.
	DiffFailed string
	// Separator joins the parts of a DiffError's text.
	Separator string
}

// English returns the default catalog, as a fresh copy.
func English() Messages {
	return Messages{
		DiffFailed: "change detection against ",
		Separator:  ": ",
	}
}

// MessagesComplete reports whether every entry is filled in.
func MessagesComplete(m Messages) bool {
	return m.DiffFailed != "" && m.Separator != ""
}

// quoted spells an outside token (the base revision) unambiguously, with
// Go quoting so a control character cannot forge a log line.
func quoted(token string) string { return strconv.Quote(token) }
