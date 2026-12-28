package cmdrender

import (
	"strconv"
	"strings"
)

// # Errors and messages
//
// An error here is a value: a closed Problem plus where it happened.  Callers
// branch on Problem (or errors.Is(err, ErrNoCommands)), never on the text.
// The build tool does not use fmt (KILN18 §3.5.1); every sentence a person
// reads is in the catalog below, following go/source-control's pattern.

// Problem says what was wrong.
type Problem int

const (
	ProblemUnknownShell Problem = iota + 1
	ProblemUnknownKey
	ProblemType
	ProblemProgramNotString
	ProblemProgramName
	ProblemArgsNotList
	ProblemArgNotString
	ProblemNULByte
	ProblemInvalidUTF8
	ProblemCmdUnsafe // cmd.exe cannot quote this character
	ProblemCommandsNotList
	ProblemCommandNotDict
	ProblemNoCommands
)

// Error reports why a command could not be rendered.
type Error struct {
	Problem Problem
	// Command and Arg are indexes into "commands" and "args", or -1.
	Command int
	Arg     int
	// Token is the offending key, program or character, already quoted so
	// that a control character in it cannot forge a log line.
	Token string
}

// problem builds an Error that is not yet tied to a command or argument.
func problem(p Problem, token string) *Error {
	return &Error{Problem: p, Command: -1, Arg: -1, Token: token}
}

// Error renders "command[1]: args[2]: <sentence> <token>".
func (e *Error) Error() string {
	m := English()
	var b strings.Builder
	if e.Command >= 0 {
		b.WriteString("command[" + strconv.Itoa(e.Command) + "]: ")
	}
	if e.Arg >= 0 {
		b.WriteString("args[" + strconv.Itoa(e.Arg) + "]: ")
	}
	b.WriteString(m.Sentences[e.Problem])
	if e.Token != "" {
		b.WriteString(" " + e.Token)
	}
	return b.String()
}

// Messages is the package's catalog: one sentence for each Problem.
type Messages struct {
	Sentences map[Problem]string
}

// English returns the default catalog, as a fresh copy.
func English() Messages {
	return Messages{Sentences: map[Problem]string{
		ProblemUnknownShell:     "unknown shell",
		ProblemUnknownKey:       "command dict has unknown key",
		ProblemType:             `command 'type' must be the string "cmd"`,
		ProblemProgramNotString: "command 'program' must be a string",
		ProblemProgramName:      "command 'program' must be a plain name of letters, digits and ._+- but is",
		ProblemArgsNotList:      "command 'args' must be a list",
		ProblemArgNotString:     "argument must be a string",
		ProblemNULByte:          "argument contains a NUL byte",
		ProblemInvalidUTF8:      "argument is not valid UTF-8",
		ProblemCmdUnsafe:        "cmd.exe cannot safely quote an argument containing",
		ProblemCommandsNotList:  "'commands' must be a list",
		ProblemCommandNotDict:   "command must be a dict",
		ProblemNoCommands:       "command list is empty",
	}}
}

// MessagesComplete reports whether every Problem has a sentence.
func MessagesComplete(m Messages) bool {
	for p := ProblemUnknownShell; p <= ProblemNoCommands; p++ {
		if m.Sentences[p] == "" {
			return false
		}
	}
	return true
}
