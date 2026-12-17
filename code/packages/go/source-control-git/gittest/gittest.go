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
//   - Hang makes Run block until the context ends, like a stuck git.
//   - IgnoreLimit returns Stdout even when it is too large, to test that
//     the adapter does not trust a misbehaving Runner.
type Runner struct {
	Stdout      []byte
	ExitCode    int
	Err         error
	Hang        bool
	IgnoreLimit bool

	mu       sync.Mutex
	commands []gitadapter.Command
}

// Run returns the scripted result.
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
	if len(r.Stdout) > cmd.MaxStdoutBytes && !r.IgnoreLimit {
		return gitadapter.Result{}, ErrTooMuchOutput
	}
	return gitadapter.Result{Stdout: append([]byte(nil), r.Stdout...), ExitCode: r.ExitCode}, nil
}

// Commands returns a copy of every command received, in order.
func (r *Runner) Commands() []gitadapter.Command {
	r.mu.Lock()
	defer r.mu.Unlock()
	return append([]gitadapter.Command(nil), r.commands...)
}
