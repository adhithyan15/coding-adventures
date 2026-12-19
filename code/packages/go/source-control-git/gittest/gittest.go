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
//   - Err fails every command.
//   - Hang makes Run block until the context ends, like a stuck git.
//   - IgnoreLimit returns output even when it is too large, to test that
//     the adapter does not trust a misbehaving Runner.
type Runner struct {
	Stdout          []byte
	ExitCode        int
	Shallow         []byte
	ShallowExitCode int
	Err             error
	Hang            bool
	IgnoreLimit     bool

	mu       sync.Mutex
	commands []gitadapter.Command
}

// FullRepository is git's answer to the shallow check in a repository
// with its whole history.
var FullRepository = []byte("false\n")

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
	if cmd.Step == gitadapter.StepShallowCheck {
		out, code = r.Shallow, r.ShallowExitCode
		if out == nil {
			out = FullRepository
		}
	}
	if len(out) > cmd.MaxStdoutBytes && !r.IgnoreLimit {
		return gitadapter.Result{}, ErrTooMuchOutput
	}
	return gitadapter.Result{Stdout: append([]byte(nil), out...), ExitCode: code}, nil
}

// Commands returns a copy of every command received, in order.
func (r *Runner) Commands() []gitadapter.Command {
	r.mu.Lock()
	defer r.mu.Unlock()
	return append([]gitadapter.Command(nil), r.commands...)
}
