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
// # Which git, and with what environment (issue #22197)
//
// This package neither looks git up nor reads the build tool's own
// environment. The composer (main) resolves git once, as an absolute path
// with every symlink resolved and refused if it lies inside the
// repository, and builds the environment from nothing with the
// source-control adapter's gitadapter.Environment (KILN19 §6.1). It passes
// both down as a Git value, the same program and environment the change
// list's adapter uses:
//
//	main ─ resolveGit, gitadapter.Environment ─▶ gitexec.Git{Program, Env}
//	          │                                     │
//	          ▼                                     ├─▶ gitdiff: -G pass, ci.yml patch
//	   gitadapter.Git (the change list)             └─▶ validator: ls-files
//
// Before, every call ran a bare "git": PATH was searched again each time,
// and the inherited environment could redirect the answer without any
// program running. GIT_DIR, GIT_WORK_TREE and GIT_INDEX_FILE point git at
// another repository or index; GIT_OBJECT_DIRECTORY and
// GIT_ALTERNATE_OBJECT_DIRECTORIES at other objects; GIT_CONFIG_COUNT,
// GIT_CONFIG_KEY_*, GIT_CONFIG_PARAMETERS and GIT_CONFIG_GLOBAL add
// configuration; GIT_EXEC_PATH swaps git's helper programs. A redirected
// git can succeed with a smaller answer, which these passes would read as
// "less to build". Now none of those can reach git: the environment holds
// only what the composer put in it.
//
// The zero Git fails closed: a Program that is not absolute gives a Cmd
// whose Run returns ErrNoProgram, without searching PATH, and every caller
// treats a failed git as "no answer" and builds more (or, for a
// validator, reports the failure). A nil Env is an empty environment,
// never "inherit".
//
// On top of whatever environment the composer gives, these are always
// appended (Go's exec keeps the last value of a repeated key, so they win):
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
//	GIT_TEST_COMMIT_GRAPH=0    a truthy value would turn the commit-graph
//	                           back on over core.commitGraph
//
// The adapter's environment already carries all but the last; repeating
// them keeps this package's guarantees independent of the composer.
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
// The environment the composer builds names no system or global
// configuration (GIT_CONFIG_NOSYSTEM, GIT_CONFIG_GLOBAL=/dev/null), so the
// operator's own settings, safe.directory included, are not read either,
// exactly as for the change list (#22198). The fully neutral, injected port
// that will replace this package is go/source-control (KILN19, issue
// #21781); these passes still need port questions of their own (a KILN18
// "tracked files" question for ls-files, line-level questions for -G and
// the ci.yml patch).
package gitexec

import (
	"context"
	"errors"
	"os/exec"
	"path/filepath"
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

// hardenedEnv is appended to the composer's environment.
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

// msgNoProgram is ErrNoProgram's text.
const msgNoProgram = "gitexec: no absolute git program was given"

// ErrNoProgram is what running a command from a Git without an absolute
// Program returns. No PATH lookup is made.
var ErrNoProgram = errors.New(msgNoProgram)

// Git is the one git the build tool's direct passes run, as the composer
// resolved it. It is a value: copy it freely; it holds no authority beyond
// naming the program and its environment.
type Git struct {
	// Program is git's absolute path, resolved once by the composer.
	// Anything else makes every command fail with ErrNoProgram.
	Program string
	// Env is the complete starting environment, built from nothing by the
	// composer (gitadapter.Environment for the repository the commands run
	// in). Nothing from the build tool's own environment is added. Nil is
	// an empty environment.
	Env []string
}

// Environment returns the environment git runs with: a copy of g.Env,
// then the hardening variables, which therefore win.
func (g Git) Environment() []string {
	env := make([]string, 0, len(g.Env)+len(hardenedEnv))
	env = append(env, g.Env...)
	return append(env, hardenedEnv...)
}

// Command returns a git command that runs subcommand in dir, hardened as
// described above. The caller sets Stdout/Stderr and runs it.
//
// Standard input is left nil, which Go connects to the null device, so a
// configuration include of /dev/stdin cannot read the build tool's input.
func (g Git) Command(dir, subcommand string, args ...string) *exec.Cmd {
	return g.CommandContext(context.Background(), dir, subcommand, args...)
}

// CommandContext is Command bound to ctx: git is killed when ctx ends. A
// configuration include pointed at a FIFO otherwise blocks git forever.
//
// A Program that is not absolute is never searched for on PATH: the
// returned Cmd carries ErrNoProgram, which its Run, Output or Start
// returns.
func (g Git) CommandContext(ctx context.Context, dir, subcommand string, args ...string) *exec.Cmd {
	argv := Args(subcommand, args...)
	if !filepath.IsAbs(g.Program) {
		return &exec.Cmd{Path: g.Program, Args: append([]string{g.Program}, argv...), Dir: dir, Env: g.Environment(), Err: ErrNoProgram}
	}
	cmd := exec.CommandContext(ctx, g.Program, argv...)
	cmd.Dir = dir
	cmd.Env = g.Environment()
	return cmd
}
