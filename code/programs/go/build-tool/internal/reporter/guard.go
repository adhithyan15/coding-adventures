package reporter

// # Keeping package output from talking to the CI runner
//
// GitHub Actions reads every line a step prints. A line such as
//
//	::error file=main.go::you broke it     (forges an annotation)
//	::add-mask::BUILT                      (hides a word from the whole log)
//	::stop-commands::abc                   (mutes every later command)
//
// is an instruction to the runner, and the runner cannot tell whether the
// build tool or a package's test printed it. Package output, package names
// and reason codes are all chosen by the package, so the report must treat
// them as data.
//
// The runner offers a quoting mechanism for exactly this:
//
//	::stop-commands::<token>    stop interpreting commands
//	...anything...              printed, never obeyed
//	::<token>::                 resume
//
// The quote is only as good as the token. A payload that contains it can
// close the quote early, so the token is (1) drawn from randomness the
// package could not know when it produced its output, and (2) checked against
// the text it is about to enclose. Each block gets its own token, because a
// token is printed to the log the moment it is used.
//
// Everything the build tool wants the runner to obey (its own ::error
// annotations) is written after the closing line, never inside a block.
//
// What the quote does NOT do. It stops workflow COMMANDS only. Problem
// matchers that setup steps registered (Go, tsc, eslint, .NET, ...) still
// scan every line, quoted or not, so a package can still raise a file
// annotation by printing a line in a matcher's format. It cannot add masks,
// mute commands or set outputs. Nor is this a sandbox: a build step running
// as the same user can write to the tool's own stdout directly.

import (
	"encoding/hex"
	"io"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/logtext"
)

// LogGuard says how to quote package-controlled text in a log. It is handed
// in by the program's entry point: this package reads neither the
// environment nor the operating system's random source.
//
// The zero value means "not on GitHub Actions": text passes through as is.
type LogGuard struct {
	// Actions is true when the log is read by a GitHub Actions runner.
	Actions bool
	// Random supplies token bytes. It must be unguessable (the entry point
	// passes a cryptographic source). Only read when Actions is true; a nil
	// or failing reader makes wrap refuse rather than print unquoted.
	Random io.Reader
}

// guardTokenAttempts bounds how often wrap draws a new token after one turns
// out to occur in the text. A real random source never collides, so reaching
// the bound means the source is broken.
const guardTokenAttempts = 4

// wrap returns body quoted for the log. Outside GitHub Actions that is body
// itself. On Actions it is body between a stop line and its resume line, with
// a newline added to body if needed so the resume line stands alone.
//
// ok is false when no safe token could be had. The caller must then drop the
// text and say so in words of its own: there is no fixed fallback token.
func (g LogGuard) wrap(body string) (quoted string, ok bool) {
	if !g.Actions {
		return body, true
	}
	if g.Random == nil {
		return "", false
	}
	if !strings.HasSuffix(body, "\n") {
		body += "\n"
	}
	// The runner compares the resume token without regard to case, so the
	// search must too. Tokens are lowercase hex.
	folded := strings.ToLower(body)
	for attempt := 0; attempt < guardTokenAttempts; attempt++ {
		token, err := githubActionsStopToken(g.Random)
		if err != nil {
			return "", false
		}
		if strings.Contains(folded, token) {
			continue
		}
		return "::stop-commands::" + token + "\n" + body + "::" + token + "::\n", true
	}
	return "", false
}

// Block returns a whole diagnostic, line breaks and all, ready to print: on
// GitHub Actions it is quoted between stop and resume lines, and elsewhere it
// is unchanged. It always ends in a newline.
//
// A diagnostic is too important to drop, so when no safe token can be had the
// message is printed on one line with its command sequences broken
// (logtext.Inert) instead of being replaced by a notice.
func (g LogGuard) Block(message string) string {
	if !strings.HasSuffix(message, "\n") {
		message += "\n"
	}
	quoted, ok := g.wrap(message)
	if !ok {
		return logtext.Inert(strings.TrimSuffix(message, "\n")) + "\n"
	}
	return quoted
}

// Writer returns a writer that sends each Write to w as one Block. It suits a
// caller that hands over a whole message per Write, as gitrunner does with a
// failed git's standard error; it would quote a chunked stream piecemeal.
// The single underlying write keeps the three parts together.
func (g LogGuard) Writer(w io.Writer) io.Writer {
	return blockWriter{guard: g, out: w}
}

type blockWriter struct {
	guard LogGuard
	out   io.Writer
}

func (b blockWriter) Write(p []byte) (int, error) {
	if _, err := io.WriteString(b.out, b.guard.Block(string(p))); err != nil {
		return 0, err
	}
	return len(p), nil
}

// githubActionsStopToken returns a 128-bit opaque token for the workflow
// command stop/resume protocol. Callers must not fall back to a fixed token.
func githubActionsStopToken(random io.Reader) (string, error) {
	var raw [16]byte
	if _, err := io.ReadFull(random, raw[:]); err != nil {
		return "", err
	}
	return hex.EncodeToString(raw[:]), nil
}
