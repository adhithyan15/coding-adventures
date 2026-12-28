// Package gitrunner is the process authority behind the build tool's
// source-control port: the Runner that the git adapter
// (go/source-control-git) hands its commands to.
//
// # Where it sits
//
//	main (the composer)
//	  │ builds gitadapter.Git{Program, RepoRoot, Runner: gitrunner.Runner{…}}
//	  ▼
//	gitdiff ──▶ sourcecontrol.ChangeProvider   (the port; all gitdiff sees)
//	                    │
//	                    ▼
//	            gitadapter.Git ──▶ gitrunner.Runner ──▶ the git process
//
// The adapter decides WHAT git runs: the absolute program, the arguments,
// the directory and the complete, hardened environment (KILN19 §6.1). This
// package only starts that exact process. It adds nothing, inherits
// nothing, and reads no more output than it was told to. Only main and
// tests import it; gitdiff never does, so change detection cannot start a
// process of its own choosing.
//
// The build tool's other git commands (the BUILD-front -G pass, the CI
// workflow patch and the ls-files validators) still go through
// internal/gitexec, because the port has no neutral question for them yet.
// They run the same absolute program, with the same environment built from
// nothing, that main resolves once and passes to both (issue #22197).
//
// # The Runner contract, clause by clause
//
//	contract (gitadapter.Runner)          how Run keeps it
//	------------------------------------  ---------------------------------------
//	run exactly that absolute program     exec.CommandContext(Program, Args...);
//	                                      no PATH lookup happens for an absolute
//	                                      path
//	in that directory                     cmd.Dir = Dir
//	with exactly that environment,        cmd.Env = a copy of Env, never nil (a
//	inheriting nothing                    nil Env would inherit the build tool's
//	                                      whole environment)
//	honour ctx                            the process is killed when ctx ends;
//	                                      WaitDelay bounds the wait for any
//	                                      grandchild still holding a pipe
//	fail rather than return more than     the stdout writer refuses the byte
//	MaxStdoutBytes                        that would exceed the limit, and Run
//	                                      returns ErrTooMuchOutput, never a
//	                                      truncated answer
//	return stdout whatever the exit       a failed run's (bounded) output is
//	status                                returned with its exit status: the
//	                                      adapter checks that "no merge base"
//	                                      printed nothing, and dropping the
//	                                      output would pass that vacuously
//	Quiet only when stderr was empty      headBuffer records whether git wrote
//	                                      a single byte to standard error
//
// Standard input is the null device, so a configuration include of
// /dev/stdin cannot read the build tool's input.
//
// # Git's own complaints
//
// When git exits non-zero, its standard error ("fatal: bad revision …") is
// the only explanation an operator gets. The port deliberately carries no
// outside text (KILN19 §2), so the Runner passes up to MaxDiagnosticBytes of
// it, unchanged, to the Diagnostics writer the composer chose (the build
// tool's own standard error). A successful run's standard error is dropped,
// as it always was.
package gitrunner

import (
	"bytes"
	"context"
	"errors"
	"io"
	"os/exec"
	"time"

	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
)

// ErrTooMuchOutput is what Run returns when git prints more than the
// command's MaxStdoutBytes. It reuses the adapter's own Problem, so this
// package carries no message text of its own.
var ErrTooMuchOutput error = gitadapter.ProblemOutputTooLarge

// MaxDiagnosticBytes bounds how much of a failed git's standard error is
// passed on: enough for git's message, not a channel for a flood.
const MaxDiagnosticBytes = 512

// waitDelay bounds how long Run waits, after git exits or is killed, for
// the pipes to close. Git started under the adapter's settings runs no
// helper programs, so this only matters if something unexpected does.
const waitDelay = 5 * time.Second

// Runner starts the adapter's commands. The zero value is ready to use and
// discards git's diagnostics.
type Runner struct {
	// Diagnostics receives a failed git's standard error, bounded by
	// MaxDiagnosticBytes and ending in a newline. Nil discards it.
	Diagnostics io.Writer
}

var _ gitadapter.Runner = Runner{}

// Run starts cmd exactly as given and waits for it.
func (r Runner) Run(ctx context.Context, cmd gitadapter.Command) (gitadapter.Result, error) {
	process := exec.CommandContext(ctx, cmd.Program, cmd.Args...)
	process.Dir = cmd.Dir
	// make, not append to nil: an empty environment must stay empty rather
	// than become nil, which exec reads as "inherit everything".
	process.Env = make([]string, len(cmd.Env))
	copy(process.Env, cmd.Env)
	process.WaitDelay = waitDelay
	stdout := &boundedBuffer{limit: cmd.MaxStdoutBytes}
	stderr := &headBuffer{limit: MaxDiagnosticBytes}
	process.Stdout, process.Stderr = stdout, stderr

	err := process.Run()
	if stdout.over {
		return gitadapter.Result{}, ErrTooMuchOutput
	}
	res := gitadapter.Result{Stdout: stdout.Bytes(), Quiet: !stderr.wrote}
	var exit *exec.ExitError
	if errors.As(err, &exit) && ctx.Err() == nil {
		r.report(stderr.Bytes())
		res.ExitCode = exit.ExitCode()
		return res, nil
	}
	if err != nil {
		if ctx.Err() != nil {
			return gitadapter.Result{}, ctx.Err()
		}
		return gitadapter.Result{}, err
	}
	return res, nil
}

// report passes a failed git's standard error to Diagnostics.
func (r Runner) report(text []byte) {
	if r.Diagnostics == nil || len(text) == 0 {
		return
	}
	if text[len(text)-1] != '\n' {
		text = append(text, '\n')
	}
	_, _ = r.Diagnostics.Write(text)
}

// boundedBuffer keeps at most limit bytes and refuses the write that would
// exceed it, which stops the copy and closes git's pipe.
//
// The buffer is a named field, not embedded: an embedded bytes.Buffer
// would bring its ReadFrom along, and io.Copy prefers ReadFrom to Write,
// so the limit would never be checked.
type boundedBuffer struct {
	buf   bytes.Buffer
	limit int
	over  bool
}

func (b *boundedBuffer) Write(p []byte) (int, error) {
	if b.over || b.buf.Len()+len(p) > b.limit {
		b.over = true
		return 0, ErrTooMuchOutput
	}
	return b.buf.Write(p)
}

// Bytes returns what was kept.
func (b *boundedBuffer) Bytes() []byte { return b.buf.Bytes() }

// headBuffer keeps the first limit bytes and quietly drops the rest, so a
// chatty git is never stopped or blocked by its own standard error. (A
// named field, for the same reason as boundedBuffer.)
type headBuffer struct {
	buf   bytes.Buffer
	limit int
	wrote bool // git wrote at least one byte, kept or not
}

func (b *headBuffer) Write(p []byte) (int, error) {
	if len(p) > 0 {
		b.wrote = true
	}
	if room := b.limit - b.buf.Len(); room > 0 {
		b.buf.Write(p[:min(len(p), room)])
	}
	// Report the whole write as taken: a short count would make io.Copy
	// stop and close git's standard error under it.
	return len(p), nil
}

// Bytes returns what was kept.
func (b *headBuffer) Bytes() []byte { return b.buf.Bytes() }
