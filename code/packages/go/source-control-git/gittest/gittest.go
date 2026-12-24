// Package gittest provides a scripted Runner for tests of the git adapter:
// it plays back git's output and records each command, so a test can check
// exactly what would have run without starting a process.
//
// Only tests import this package, so it is never linked into a shipped
// binary.
package gittest

import (
	"context"
	"sync"

	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
)

// ErrTooMuchOutput is what Runner returns when Stdout exceeds the command's
// MaxStdoutBytes, as a real Runner must. It reuses the adapter's Problem so
// this package carries no text of its own.
var ErrTooMuchOutput error = gitadapter.ProblemOutputTooLarge

// Runner plays back a scripted result.
//
//   - Stdout and ExitCode answer the diff.
//   - Shallow and ShallowExitCode answer the shallow check that runs first.
//     A nil Shallow answers as git does for a full repository.
//   - SharedPoint and SharedPointExitCode answer the shared-point check,
//     which runs only after the diff exits non-zero. A nil SharedPoint with
//     exit code 0 answers as git does when the revisions share a point
//     (SharedPointFound); use NoSharedPoint for unrelated histories.
//   - History and HistoryExitCode answer the readable-history check, which
//     runs only after "no shared point". A nil History with exit code 0
//     answers as git does when both histories can be read
//     (HistoryReadable).
//   - Direct and DirectExitCode answer the direct diff, which runs only
//     when the revisions share no point and both histories can be read.
//   - Noisy marks steps whose git writes to standard error. Every other
//     step reports Quiet, as a watching Runner does.
//   - Err fails every command.
//   - Hang makes Run block until the context ends, like a stuck git.
//   - IgnoreLimit returns output even when it is too large, to test that
//     the adapter does not trust a misbehaving Runner.
type Runner struct {
	Stdout          []byte
	ExitCode        int
	Shallow         []byte
	ShallowExitCode int
	// SharedPoint, History and Direct (and their exit codes) answer the
	// steps that run only after a failed diff (see above).
	SharedPoint         []byte
	SharedPointExitCode int
	History             []byte
	HistoryExitCode     int
	Direct              []byte
	DirectExitCode      int
	Noisy               map[gitadapter.Step]bool
	Err                 error
	Hang                bool
	IgnoreLimit         bool

	mu       sync.Mutex
	commands []gitadapter.Command
}

// FullRepository is git's answer to the shallow check in a repository
// with its whole history.
var FullRepository = []byte("false\n")

// SharedPointFound is git's answer to the shared-point check when the two
// revisions have a merge base: its object id and a newline.
var SharedPointFound = []byte("0123456789abcdef0123456789abcdef01234567\n")

// HistoryReadable is git's answer to the readable-history check when every
// commit reachable from both revisions can be read: their count.
var HistoryReadable = []byte("3\n")

// NoSharedPoint is git's exit status for the shared-point check when the
// revisions share no history; it prints nothing.
const NoSharedPoint = 1

// Run returns the scripted result for the command's step.
func (r *Runner) Run(ctx context.Context, cmd gitadapter.Command) (gitadapter.Result, error) {
	r.mu.Lock()
	r.commands = append(r.commands, cmd)
	r.mu.Unlock()
	if r.Hang {
		<-ctx.Done()
		return gitadapter.Result{}, ctx.Err()
	}
	if r.Err != nil {
		return gitadapter.Result{}, r.Err
	}
	out, code := r.Stdout, r.ExitCode
	switch cmd.Step {
	case gitadapter.StepShallowCheck:
		out, code = r.Shallow, r.ShallowExitCode
		if out == nil {
			out = FullRepository
		}
	case gitadapter.StepSharedPoint:
		out, code = r.SharedPoint, r.SharedPointExitCode
		if out == nil && code == 0 {
			out = SharedPointFound
		}
	case gitadapter.StepReadableHistory:
		out, code = r.History, r.HistoryExitCode
		if out == nil && code == 0 {
			out = HistoryReadable
		}
	case gitadapter.StepDirectDiff:
		out, code = r.Direct, r.DirectExitCode
	}
	if len(out) > cmd.MaxStdoutBytes && !r.IgnoreLimit {
		return gitadapter.Result{}, ErrTooMuchOutput
	}
	return gitadapter.Result{
		Stdout:   append([]byte(nil), out...),
		ExitCode: code,
		Quiet:    !r.Noisy[cmd.Step],
	}, nil
}

// Commands returns a copy of every command received, in order.
func (r *Runner) Commands() []gitadapter.Command {
	r.mu.Lock()
	defer r.mu.Unlock()
	return append([]gitadapter.Command(nil), r.commands...)
}
