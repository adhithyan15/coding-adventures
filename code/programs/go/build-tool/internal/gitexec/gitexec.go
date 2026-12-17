// Package gitexec is the build tool's one way to start git.
//
// # Why one door
//
// A repository's own configuration file, .git/config, can name programs
// for git to run while it only reads:
//
//	diff.external, diff.<driver>.command   an external diff program
//	diff.<driver>.textconv                  a filter run on each file's
//	                                        content (also by "diff -G")
//	core.fsmonitor                          a file-system monitor program
//	remote.<name>.uploadpack, core.sshCommand, credential helpers
//	                                        run by a fetch, and a partial
//	                                        clone fetches a missing object
//	                                        on demand during a diff
//
// An earlier build step with write access to the checkout could plant any
// of these, and the build tool's next "git diff" would run it with the
// build tool's authority (issue #21793). This package closes those doors
// for every git command the build tool runs, so no call site can forget.
//
// # How
//
// Every command gets, before the subcommand:
//
//	--no-pager
//	-c core.fsmonitor=false           no file-system monitor program
//	-c core.hooksPath=/dev/null       no hooks
//	-c diff.submodule=short           a submodule diff never starts a child
//	                                  "git diff" inside the submodule, which
//	                                  would not inherit --no-ext-diff and
//	                                  would read the submodule's own config
//	-c core.alternateRefsCommand=     a lazy fetch in a repository with
//	                                  alternates runs this program
//	-c credential.helper=             (empty) clears the helper list, so a
//	                                  fetch runs no configured helper
//	-c core.askPass=                  no configured password program
//
// Command-line -c settings take precedence over every configuration file,
// so the repository cannot turn them back on; they also reach the child
// processes git starts (through GIT_CONFIG_PARAMETERS). A diff also gets
//
//	--no-ext-diff --no-textconv --submodule=short
//
// right after "diff". The environment is the inherited one, plus:
//
//	GIT_ALLOW_PROTOCOL=https   a lazy fetch (CI checks out a blob:none
//	                           partial clone, so a patch diff needs one) may
//	                           use https only: no file, ssh or ext transport,
//	                           so no remote.*.uploadpack or core.sshCommand
//	                           runs. Repository config cannot widen this.
//	GIT_TERMINAL_PROMPT=0      never wait for a password
//	GIT_OPTIONAL_LOCKS=0       do not write the index while reading
//
// Later entries win in Go's exec, so these override anything inherited.
//
// The user's own system and global configuration are still read: they
// belong to whoever runs the build tool (for example safe.directory), not
// to the repository being built. The fully neutral, injected port that
// replaces this package is go/source-control (KILN19, issue #21781).
package gitexec

import (
	"os"
	"os/exec"
)

// nullDevice is the empty hooks directory. Git for Windows maps this
// spelling to NUL, so one spelling serves every platform.
const nullDevice = "/dev/null"

// globalArgs go before the subcommand.
var globalArgs = []string{
	"--no-pager",
	"-c", "core.fsmonitor=false",
	"-c", "core.hooksPath=" + nullDevice,
	"-c", "diff.submodule=short",
	"-c", "core.alternateRefsCommand=",
	"-c", "credential.helper=",
	"-c", "core.askPass=",
}

// diffArgs go right after "diff".
var diffArgs = []string{"--no-ext-diff", "--no-textconv", "--submodule=short"}

// hardenedEnv is appended to the inherited environment.
var hardenedEnv = []string{
	"GIT_ALLOW_PROTOCOL=https",
	"GIT_TERMINAL_PROMPT=0",
	"GIT_OPTIONAL_LOCKS=0",
}

// Args returns the full argument list for running git in dir with the
// given subcommand and arguments. It is exported so tests can check the
// exact command.
//
//	Args("diff", "--name-only", "a...b")
//	  → --no-pager -c core.fsmonitor=false … -c core.askPass=
//	    diff --no-ext-diff --no-textconv --submodule=short --name-only a...b
func Args(subcommand string, args ...string) []string {
	out := make([]string, 0, len(globalArgs)+1+len(diffArgs)+len(args))
	out = append(out, globalArgs...)
	out = append(out, subcommand)
	if subcommand == "diff" {
		out = append(out, diffArgs...)
	}
	return append(out, args...)
}

// Env returns the environment git runs with: the inherited one, overridden
// by the hardening variables.
func Env() []string {
	return append(os.Environ(), hardenedEnv...)
}

// Command returns a git command that runs subcommand in dir, hardened as
// described above. The caller sets Stdout/Stderr and runs it.
func Command(dir, subcommand string, args ...string) *exec.Cmd {
	cmd := exec.Command("git", Args(subcommand, args...)...)
	cmd.Dir = dir
	cmd.Env = Env()
	return cmd
}
