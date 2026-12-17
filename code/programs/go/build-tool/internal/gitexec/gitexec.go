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
//	--work-tree=.                     the command's directory is the work
//	                                  tree: core.worktree in the repository's
//	                                  config cannot move it to a parent, which
//	                                  would make every path a subdirectory
//	                                  path and empty every answer (callers
//	                                  always pass the repository root)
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
//	-c core.commitGraph=false         a planted .git/objects/info/commit-graph
//	                                  cannot swap the root tree (or the
//	                                  parents) git uses for a commit, which
//	                                  would make a diff between two commit
//	                                  ids list fewer files
//	-c advice.graftFileDeprecated=false
//	                                  GIT_GRAFT_FILE (below) makes git print
//	                                  a deprecation hint on every call
//
// Command-line -c settings take precedence over every configuration file,
// so the repository cannot turn them back on; they also reach the child
// processes git starts (through GIT_CONFIG_PARAMETERS). A diff also gets,
// right after "diff":
//
//	--no-ext-diff --no-textconv   no external diff, no content filter
//	--submodule=short             no child diff inside a submodule
//	--ignore-submodules=none      .gitmodules "ignore = all" or
//	                              diff.ignoreSubmodules cannot hide a
//	                              changed submodule from the change list
//	--no-color --text             color.diff=always or a "-diff" / binary
//	                              attribute cannot turn a patch into text
//	                              the caller reads as "no changed lines"
//	--no-relative                 diff.relative cannot cut the change list
//	                              down to the current subdirectory
//	--inter-hunk-context=0        diff.interHunkContext cannot fuse nearby
//	                              hunks, which would turn the unchanged
//	                              lines between them into context a hunk
//	                              classifier reads as the hunk's toolchain
//
// The environment is the inherited one, plus:
//
//	GIT_NO_LAZY_FETCH=1        never fetch a missing object (git 2.44+)
//	GIT_ALLOW_PROTOCOL=        (empty) no transport at all, which also stops
//	                           older gits; repository config cannot widen it
//	GIT_TERMINAL_PROMPT=0      never wait for a password
//	GIT_OPTIONAL_LOCKS=0       do not write the index while reading
//	GIT_NO_REPLACE_OBJECTS=1   refs/replace cannot swap what a diff sees
//	GIT_GRAFT_FILE=/dev/null   .git/info/grafts cannot rewrite ancestry,
//	                           which would move the merge base forward and
//	                           hide committed changes from the change list
//	GIT_TEST_COMMIT_GRAPH=0    an inherited truthy value would turn the
//	                           commit-graph back on over core.commitGraph
//
// These settings cover what repository configuration and info files can
// do. They are not a defence against someone who can rewrite .git outright:
// refs, packed-refs and loose objects (git does not re-hash an object when
// it reads one) can make any diff say less. What stays true even then is
// that git starts no program and fetches nothing.
//
// No fetch at all, not even over https. A fetch's destination is chosen by
// the repository (remote.<name>.url, url.<base>.insteadOf), and its http.*
// keys steer the https session: http.cookieFile with http.saveCookies
// overwrites any file the build tool can write, http.curloptResolve with
// http.sslVerify=false sends the operator's own credentials (an
// http.<url>.extraHeader in their global config) to another host, and the
// request itself is an outbound channel. Pinning those keys one by one
// cannot keep up, so the build tool never fetches. A partial clone (CI
// checks out with "filter: blob:none") must therefore have the blobs a
// patch diff needs before the build tool runs; CI's detect job fetches them
// under the workflow's own authority. When a blob is still missing, the diff
// fails and every caller falls back to building more, never less.
//
// The -c settings that blank fetch-time programs stay as a second layer, in
// case a later change lets a fetch through.
//
// Later entries win in Go's exec, so these override anything inherited.
//
// The user's own system and global configuration are still read: they
// belong to whoever runs the build tool (for example safe.directory), not
// to the repository being built. The fully neutral, injected port that
// replaces this package is go/source-control (KILN19, issue #21781).
package gitexec

import (
	"context"
	"os"
	"os/exec"
)

// nullDevice is the empty hooks directory. Git for Windows maps this
// spelling to NUL, so one spelling serves every platform.
const nullDevice = "/dev/null"

// globalArgs go before the subcommand.
var globalArgs = []string{
	"--no-pager",
	"--work-tree=.",
	"-c", "core.fsmonitor=false",
	"-c", "core.hooksPath=" + nullDevice,
	"-c", "diff.submodule=short",
	"-c", "core.alternateRefsCommand=",
	"-c", "credential.helper=",
	"-c", "core.askPass=",
	"-c", "core.commitGraph=false",
	"-c", "advice.graftFileDeprecated=false",
}

// diffArgs go right after "diff".
var diffArgs = []string{
	"--no-ext-diff", "--no-textconv", "--submodule=short",
	"--ignore-submodules=none", "--no-color", "--text", "--no-relative",
	"--inter-hunk-context=0",
}

// hardenedEnv is appended to the inherited environment.
var hardenedEnv = []string{
	"GIT_NO_LAZY_FETCH=1",
	"GIT_ALLOW_PROTOCOL=",
	"GIT_TERMINAL_PROMPT=0",
	"GIT_OPTIONAL_LOCKS=0",
	"GIT_NO_REPLACE_OBJECTS=1",
	"GIT_GRAFT_FILE=" + nullDevice,
	"GIT_TEST_COMMIT_GRAPH=0",
}

// Args returns the full argument list for running git in dir with the
// given subcommand and arguments. It is exported so tests can check the
// exact command.
//
//	Args("diff", "--name-only", "a...b")
//	  → --no-pager --work-tree=. -c core.fsmonitor=false …
//	    -c advice.graftFileDeprecated=false
//	    diff --no-ext-diff --no-textconv --submodule=short
//	    --ignore-submodules=none --no-color --text --no-relative
//	    --inter-hunk-context=0 --name-only a...b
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
//
// Standard input is left nil, which Go connects to the null device, so a
// configuration include of /dev/stdin cannot read the build tool's input.
func Command(dir, subcommand string, args ...string) *exec.Cmd {
	return CommandContext(context.Background(), dir, subcommand, args...)
}

// CommandContext is Command bound to ctx: git is killed when ctx ends. A
// configuration include pointed at a FIFO otherwise blocks git forever.
func CommandContext(ctx context.Context, dir, subcommand string, args ...string) *exec.Cmd {
	cmd := exec.CommandContext(ctx, "git", Args(subcommand, args...)...)
	cmd.Dir = dir
	cmd.Env = Env()
	return cmd
}
