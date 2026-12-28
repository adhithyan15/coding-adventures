package host

// messages.go — every user-visible string the host adapters write
// ================================================================
//
// The host package used fmt for four error messages and for the lines it
// prints. They are kept here instead, as constants (KILN18 §3.5.1, issue
// #21842): one place to read every message, to check it, and one day to
// translate it, with no format verbs that could be misused.
//
// Each message is byte-for-byte what fmt produced before
// (TestMessagesMatchTheFmtOutput checks it).

import (
	"errors"
	"io"
	"strconv"
)

// Errors of eventDefaultBranch, read from GitHub's event file. Every one
// makes the caller fail closed.
const (
	msgEventPathUnset       = "GITHUB_EVENT_PATH is not set"
	msgEventNotRegular      = "event file is not a regular file"
	msgEventTooLargePrefix  = "event file exceeds "
	msgEventTooLargeSuffix  = " bytes"
	msgEventNoDefaultBranch = "event file has no repository.default_branch"
)

var (
	errEventPathUnset       = errors.New(msgEventPathUnset)
	errEventNotRegular      = errors.New(msgEventNotRegular)
	errEventTooLarge        = errors.New(msgEventTooLargePrefix + strconv.Itoa(maxEventBytes) + msgEventTooLargeSuffix)
	errEventNoDefaultBranch = errors.New(msgEventNoDefaultBranch)
)

// GitHub workflow-command syntax
// (https://docs.github.com/actions/reference/workflow-commands-for-github-actions):
//
//	::error title=T::message
//	::group::name
//	::endgroup::
const (
	cmdMarker    = "::"
	cmdGroup     = "::group::"
	cmdEndGroup  = "::endgroup::"
	cmdTitleProp = " title="
)

// Prefixes of the plain-text report (reportPlain).
const (
	plainGroupOpen  = "== "
	plainGroupClose = " =="
	plainWarning    = "warning: "
	plainError      = "error: "
	plainNotice     = "note: "
	plainTitleSep   = ": "
)

// writeLine writes s and a newline in one Write, as fmt.Fprintln(w, s) did.
// Like the fmt calls it replaces, it ignores the write's error: a report
// line that cannot be written has nowhere else to go.
func writeLine(w io.Writer, s string) {
	_, _ = io.WriteString(w, s+"\n")
}
