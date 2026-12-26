package trace

// messages.go — the text Diagnose and the cross-check print
// ===========================================================
//
// Two places in this package wrote text with fmt: Diagnose, which builds a
// short report of why the line readers refused a trace, and the cross-check
// (parseCrossChecked), which prints a mismatch to standard error before it
// panics.  The text is kept here instead, as constants and small builders
// (KILN18 §3.5.1, issue #21842): one place to read every line, to check it,
// and one day to translate it, with no format verbs that could be misused.
//
// Every builder returns exactly the bytes the fmt call it replaced wrote:
//
//	fmt verb   here
//	--------   -------------------------------------------------
//	%d         strconv.Itoa / strconv.FormatInt
//	%v (bool)  strconv.FormatBool ("true" / "false")
//	%q         strconv.Quote (fmt's %q on a string, with no flags)
//	%s         the string itself
//
// TestMessagesMatchTheFmtOutput keeps the old fmt calls and checks each
// builder against them, byte for byte.

import (
	"io"
	"strconv"
)

// diagIndent starts every line of Diagnose's report and of a window.
const diagIndent = "  "

// The first lines of Diagnose's report.
const (
	// "  trace: <n> bytes, <n> lines, ends with newline: <bool>, helper root: <bool>\n"
	diagTracePrefix     = diagIndent + "trace: "
	diagTraceBytes      = " bytes, "
	diagTraceLines      = " lines, ends with newline: "
	diagTraceHelperRoot = ", helper root: "

	// Diagnose is pass 1 (the line reader) only.
	diagPassOneOnly = diagIndent + "pass 1 only: if both readers accepted, any refusal is in pass 2 (the model), not shown here\n"

	// "  <reader>: accepted pass 1 (stop line <n>)\n"
	diagAcceptedMiddle = ": accepted pass 1 (stop line "
	diagAcceptedSuffix = ")\n"

	// "  <reader>: refused "<reason>" at error line <n>, stop line <n>\n"
	diagRefusedMiddle = ": refused "
	diagRefusedAtLine = " at error line "
	diagRefusedStop   = ", stop line "

	// "  grammar panics recovered: <n>\n"
	diagPanicsPrefix = diagIndent + "grammar panics recovered: "

	// "  error line (<reader>):\n<window>\n"
	diagErrorLinePrefix = diagIndent + "error line ("
	diagErrorLineSuffix = "):\n"

	// "  last earlier line of pid <n>:\n<window>\n"
	diagLastOfPidPrefix = diagIndent + "last earlier line of pid "

	// "  window around line <n>:\n<window>\n"
	diagWindowPrefix = diagIndent + "window around line "

	diagHeadingEnd = ":\n"
	newline        = "\n"
)

// The names Diagnose gives the two line readers.
const (
	readerOld     = "old scanner"
	readerGrammar = "grammar reader"
)

// windowSep separates a window line's number from its quoted text.
const windowSep = ": "

func diagTraceLine(size, lines int, endsNL, helperRoot bool) string {
	return diagTracePrefix + strconv.Itoa(size) + diagTraceBytes + strconv.Itoa(lines) +
		diagTraceLines + strconv.FormatBool(endsNL) + diagTraceHelperRoot + strconv.FormatBool(helperRoot) + newline
}

func diagAcceptedLine(reader string, stop int) string {
	return diagIndent + reader + diagAcceptedMiddle + strconv.Itoa(stop) + diagAcceptedSuffix
}

func diagRefusedLine(reader, reason string, line, stop int) string {
	return diagIndent + reader + diagRefusedMiddle + strconv.Quote(reason) + diagRefusedAtLine +
		strconv.Itoa(line) + diagRefusedStop + strconv.Itoa(stop) + newline
}

func diagPanicsLine(n int64) string {
	return diagPanicsPrefix + strconv.FormatInt(n, 10) + newline
}

func diagErrorLineBlock(reader, window string) string {
	return diagErrorLinePrefix + reader + diagErrorLineSuffix + window + newline
}

func diagLastOfPidBlock(pid int, window string) string {
	return diagLastOfPidPrefix + strconv.Itoa(pid) + diagHeadingEnd + window + newline
}

func diagWindowBlock(line int, window string) string {
	return diagWindowPrefix + strconv.Itoa(line) + diagHeadingEnd + window + newline
}

// windowLine is one line of a window: the mark ("> " for the line the
// window is about, "  " otherwise), its 1-based number and its quoted text.
func windowLine(mark string, n int, quoted string) string {
	return diagIndent + mark + strconv.Itoa(n) + windowSep + quoted + newline
}

// writeLine writes s and a newline in one Write, as fmt.Fprintln(w, s) did.
// Like the fmt call it replaces, it ignores the write's error: the line is a
// diagnostic printed just before a panic, and has nowhere else to go.
func writeLine(w io.Writer, s string) {
	_, _ = io.WriteString(w, s+newline)
}
