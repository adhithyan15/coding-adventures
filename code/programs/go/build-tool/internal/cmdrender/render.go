// render.go -- Convert structured command dicts to shell strings.
//
// ============================================================================
// OVERVIEW
// ============================================================================
//
// When BUILD rules use cmd() from cmd.star, they produce structured command
// dicts like:
//
//	{"type": "cmd", "program": "python", "args": ["-m", "pytest", "--cov"]}
//
// The executor, however, runs a *line of shell* (`sh -c <line>`, or
// `cmd /C <line>` on Windows).  Between the two sits a translation with one
// job: the program must receive exactly the strings in "args".  The shell
// must not get a say.
//
// Think of the shell as an over-eager secretary who rewrites any message that
// looks like an instruction.  "$(rm -rf .)" becomes the output of that
// command, "*.go" becomes a list of files, ";" ends the sentence and starts a
// new one.  Quoting is the sealed envelope that stops the secretary reading.
//
// The algorithm is specified in code/specs/15-os-aware-build-rules.md
// ("Command Rendering").
//
// ============================================================================
// POSIX sh: ONE KIND OF ENVELOPE
// ============================================================================
//
// Inside single quotes, sh gives NO character a special meaning -- not $, not
// backticks, not backslash, not newline.  The only thing that cannot appear is
// a single quote itself, so for each one we close the envelope, add an escaped
// quote, and open a new one:
//
//	it's   ->   'it'\''s'
//	            '  '   '
//	            |  |   +-- reopen
//	            |  +------ a literal quote, outside any envelope
//	            +--------- close
//
// Double quotes would NOT do: sh still expands $ and backticks inside them.
//
// ============================================================================
// Windows cmd.exe: REFUSE WHAT CANNOT BE SEALED
// ============================================================================
//
// cmd.exe has no equivalent envelope.  Its double quotes stop & | < > ^ ( )
// from acting, but some characters get through anyway:
//
//	character        why quoting does not help
//	---------------  -------------------------------------------------------
//	%                %NAME% is expanded even inside quotes
//	!                !NAME! is expanded if delayed expansion is enabled
//	"                cmd does not understand \" so the quote state flips
//	CR, LF, controls end or corrupt the command line
//
// So the Windows renderer returns an error for these instead of emitting them.
// A build that stops is recoverable; a build that runs text is not.
//
// Note on scope: quoting protects the shell that launches the program.  It
// cannot control what the program then does with its arguments (`sh -c`,
// `eval`, a batch file re-reading %~1).  That is the rule author's choice.
package cmdrender

import (
	"regexp"
	"strconv"
	"strings"
	"unicode/utf8"
)

// Shell names the command interpreter a line is rendered for.  It is always
// passed in by the caller: this package never asks the host what it is, so a
// Linux test can check Windows rendering and vice versa.
type Shell int

const (
	// POSIX is `sh -c`.  The zero value is deliberately not a shell, so a
	// forgotten field is an error rather than a silent default.
	POSIX Shell = iota + 1
	// CmdExe is `cmd /C`.
	CmdExe
)

// ShellForOS returns the shell the executor uses on the operating system
// named by goos (a runtime.GOOS value).
func ShellForOS(goos string) Shell {
	if goos == "windows" {
		return CmdExe
	}
	return POSIX
}

// ErrNoCommands reports a command list with nothing to run.  It is an error
// because a build that runs nothing would otherwise look like one that passed.
var ErrNoCommands error = problem(ProblemNoCommands, "")

// programPattern is the set of names a "program" may have.  It contains no
// character either shell treats specially, which is what lets the Windows
// renderer emit the program bare.
var programPattern = regexp.MustCompile(`^[A-Za-z0-9._+-]+$`)

// RenderCommand converts a single command dict to a shell line.
//
// The dict must have exactly the keys "type" (the string "cmd"), "program"
// (a string matching programPattern) and "args" (a list of strings).  Nothing
// is converted: a number in "args" is a mistake in the rule, not a string.
func RenderCommand(cmdDict map[string]interface{}, shell Shell) (string, error) {
	if shell != POSIX && shell != CmdExe {
		return "", problem(ProblemUnknownShell, strconv.Itoa(int(shell)))
	}
	// Name the smallest unknown key, so the message does not depend on Go's
	// random map order.
	unknown, found := "", false
	for key := range cmdDict {
		if key != "type" && key != "program" && key != "args" && (!found || key < unknown) {
			unknown, found = key, true
		}
	}
	if found {
		return "", problem(ProblemUnknownKey, strconv.Quote(unknown))
	}
	if kind, ok := cmdDict["type"].(string); !ok || kind != "cmd" {
		return "", problem(ProblemType, "")
	}
	program, ok := cmdDict["program"].(string)
	if !ok {
		return "", problem(ProblemProgramNotString, "")
	}
	if !programPattern.MatchString(program) {
		return "", problem(ProblemProgramName, strconv.Quote(program))
	}
	args, ok := cmdDict["args"].([]interface{})
	if !ok {
		return "", problem(ProblemArgsNotList, "")
	}

	// POSIX quotes the program too, which also stops a name such as "if"
	// being read as a reserved word.  cmd.exe must see it bare: a line that
	// starts with a quote has its first and last quotes removed by /C.
	parts := make([]string, 0, len(args)+1)
	if shell == POSIX {
		parts = append(parts, quotePOSIX(program))
	} else {
		parts = append(parts, program)
	}

	for i, raw := range args {
		arg, ok := raw.(string)
		if !ok {
			err := problem(ProblemArgNotString, "")
			err.Arg = i
			return "", err
		}
		quoted, err := quoteArg(arg, shell)
		if err != nil {
			err.Arg = i
			return "", err
		}
		parts = append(parts, quoted)
	}

	return strings.Join(parts, " "), nil
}

// RenderCommands converts the value of a target's "commands" key to shell
// lines.  It takes the raw value, not a slice, so that "not a list" is decided
// here with the other errors.  None (nil) entries are commands for another
// platform and are dropped; if nothing is left, that is ErrNoCommands.
//
// Whether the key exists at all is the caller's question: only a target with
// NO "commands" key may use the legacy per-language generator.
func RenderCommands(value interface{}, shell Shell) ([]string, error) {
	cmds, ok := value.([]interface{})
	if !ok {
		return nil, problem(ProblemCommandsNotList, "")
	}
	var result []string
	for i, cmdRaw := range cmds {
		if cmdRaw == nil {
			continue
		}
		cmdDict, ok := cmdRaw.(map[string]interface{})
		if !ok {
			err := problem(ProblemCommandNotDict, "")
			err.Command = i
			return nil, err
		}
		rendered, err := RenderCommand(cmdDict, shell)
		if err != nil {
			// RenderCommand returns only *Error, freshly made for this call.
			err.(*Error).Command = i
			return nil, err
		}
		result = append(result, rendered)
	}
	if len(result) == 0 {
		return nil, ErrNoCommands
	}
	return result, nil
}

// quoteArg seals one argument for the given shell, or explains why it cannot.
func quoteArg(arg string, shell Shell) (string, *Error) {
	// No operating system can put a NUL inside an argument, and invalid
	// UTF-8 would not survive the JSON build plan unchanged.
	if strings.IndexByte(arg, 0) >= 0 {
		return "", problem(ProblemNULByte, "")
	}
	if !utf8.ValidString(arg) {
		return "", problem(ProblemInvalidUTF8, "")
	}
	if shell == POSIX {
		return quotePOSIX(arg), nil
	}
	return quoteCmdExe(arg)
}

// quotePOSIX single-quotes s.  See the diagram at the top of this file.
func quotePOSIX(s string) string {
	return "'" + strings.ReplaceAll(s, "'", `'\''`) + "'"
}

// quoteCmdExe double-quotes s for cmd.exe, refusing what quotes cannot hold.
//
// The one adjustment concerns the program that receives the line, not cmd.
// The Microsoft C runtime reads backslash-quote as a literal quote, so an
// argument ending in a backslash, such as C:\dir\, would swallow its own
// closing quote.  Doubling only the TRAILING backslashes fixes that:
//
//	C:\a\b    ->  "C:\a\b"      (inner backslashes are already literal)
//	C:\dir\   ->  "C:\dir\\"    (the runtime reads \\" as \ then close)
func quoteCmdExe(s string) (string, *Error) {
	for _, r := range s {
		if r == '"' || r == '%' || r == '!' || (r < 0x20 && r != '\t') || r == 0x7f {
			return "", problem(ProblemCmdUnsafe, strconv.QuoteRune(r))
		}
	}
	trailing := len(s) - len(strings.TrimRight(s, `\`))
	return `"` + s + strings.Repeat(`\`, trailing) + `"`, nil
}
