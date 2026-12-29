package validator

import "strconv"

// # Messages: sentences a person reads
//
// New checks keep their wording here instead of building it with fmt
// (the fmt ratchet, issue #21842, following internal/gitdiff/messages.go).
// Older checks in this package still use fmt and move over as they change.

// Messages is the package's catalog.
type Messages struct {
	// UnlockedVitest says why the line is refused; the quoted line follows it.
	UnlockedVitest string
	// UnlockedVitestFix says what to write; the locked command follows it.
	UnlockedVitestFix string
}

// English returns the default catalog, as a fresh copy.
func English() Messages {
	return Messages{
		UnlockedVitest: "runs vitest through npx or npm exec, which can run or " +
			"download a copy the lockfile does not pin: ",
		UnlockedVitestFix: ". Run the installed one instead, after `npm ci`, " +
			"keeping the same arguments: ",
	}
}

// unlockedVitestProblem is one finding of validateNoUnlockedVitest. The line
// is Go-quoted so a control character in it cannot forge a log line.
func unlockedVitestProblem(m Messages, pkg, buildFile string, lineNumber int, line string) string {
	return pkg + " (" + buildFile + " line " + strconv.Itoa(lineNumber) + "): " +
		m.UnlockedVitest + strconv.Quote(line) +
		m.UnlockedVitestFix + "`" + lockedVitest + "`"
}
