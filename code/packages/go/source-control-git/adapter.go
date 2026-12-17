// Package gitadapter answers the source-control port's question, "what
// changed?", from a git repository.
//
// It is one adapter among many. Code that consumes the answer imports
// go/source-control and depends on its ChangeProvider interface; only the
// composer, at the application boundary, imports this package and picks it.
// Nothing git-specific leaves this package: revisions stay opaque tokens,
// renames become a deletion and an addition, and the result is the port's
// canonical ChangeSet.
//
// # How it asks git
//
//	git --no-pager -c core.fsmonitor=false -c core.hooksPath=/dev/null
//	    -c core.commitGraph=false -c advice.graftFileDeprecated=false diff
//	    --no-ext-diff --no-textconv --no-color --no-renames --no-relative
//	    --ignore-submodules=none -O/dev/null --name-status -z
//	    --end-of-options FROM...TO --
//
// with an environment that names no global or system config and no grafts
// file. A repository's own .git/config can point git at programs to run
// (diff.external, core.fsmonitor, textconv drivers, hooks), and its info
// files can rewrite ancestry (info/grafts, objects/info/commit-graph); every
// one of those is switched off above. tokens.go explains each option.
//
// # It starts no process itself
//
// The adapter builds a Command and hands it to a Runner the composer
// injects. The Runner must run exactly that program, in that directory,
// with exactly that environment (inheriting nothing), and stop reading after
// MaxStdoutBytes (it must fail or report the overflow, never truncate). That keeps process authority at the application boundary,
// where it can be scoped, and lets tests script git's output (gittest).
//
// # Errors without fmt
//
// Like the port, this package does no text formatting. A failure is an
// *Error carrying a closed Problem value; messages.go holds the sentences.
package gitadapter

import (
	"context"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
)

// Command is one process for a Runner to start.
type Command struct {
	Program        string   // absolute path to git
	Args           []string // arguments, not including the program
	Dir            string   // absolute working directory
	Env            []string // the complete environment; nothing is inherited
	MaxStdoutBytes int      // fail rather than return more than this
}

// Result is what a finished process produced.
type Result struct {
	Stdout   []byte
	ExitCode int
}

// Runner starts a process and waits for it, honouring ctx. It must not
// return more than cmd.MaxStdoutBytes of output: it returns an error
// instead. The composer supplies one; gittest supplies a scripted one.
type Runner interface {
	Run(ctx context.Context, cmd Command) (Result, error)
}

// Git is a ChangeProvider backed by a git repository.
type Git struct {
	Program  string    // absolute path to the git executable
	RepoRoot string    // absolute path to the repository's working tree
	Runner   Runner    // how to start git
	Limits   sc.Limits // bounds on the answer
}

var _ sc.ChangeProvider = Git{}

// Changes asks git which paths changed on q.To since the point it shares
// with q.From.
func (g Git) Changes(ctx context.Context, q sc.Query) (sc.ChangeSet, error) {
	cmd, err := g.Command(q)
	if err != nil {
		return sc.ChangeSet{}, err
	}
	res, err := g.Runner.Run(ctx, cmd)
	if err != nil {
		return sc.ChangeSet{}, &Error{Problem: ProblemRunFailed, Index: -1, Err: err}
	}
	if res.ExitCode != 0 {
		return sc.ChangeSet{}, &Error{Problem: ProblemNonZeroExit, Index: res.ExitCode}
	}
	if len(res.Stdout) >= cmd.MaxStdoutBytes {
		// The Runner was asked for at most MaxInput bytes and given room for
		// one more. Output that fills the room means git said more than the
		// limit allows, or a Runner truncated silently instead of failing.
		// Either way the answer may be missing paths: refuse it.
		return sc.ChangeSet{}, &Error{Problem: ProblemOutputTooLarge, Index: -1}
	}
	changes, err := ParseNameStatus(res.Stdout, g.Limits.MaxChanges)
	if err != nil {
		return sc.ChangeSet{}, err
	}
	set, err := sc.NewChangeSet(changes, g.Limits)
	if err != nil {
		return sc.ChangeSet{}, &Error{Problem: ProblemPathRefused, Index: -1, Err: err}
	}
	return set, nil
}

// Command returns the exact process Changes would run for q, after checking
// the adapter's configuration and both revisions.
func (g Git) Command(q sc.Query) (Command, error) {
	parent, ok := parentDir(g.RepoRoot)
	if g.Runner == nil || !g.Limits.Valid() || g.Limits.MaxInput == maxInt || !isAbsolute(g.Program) || !ok {
		return Command{}, &Error{Problem: ProblemInvalidConfig, Index: -1}
	}
	if !q.Valid() {
		return Command{}, &Error{Problem: ProblemIncompleteQuery, Index: -1}
	}
	from, to := q.From.Text(), q.To.Text()
	if !safeRevision(from) || !safeRevision(to) {
		return Command{}, &Error{Problem: ProblemInvalidRevision, Index: -1}
	}
	args := make([]string, 0, len(diffArgsBefore)+1+len(diffArgsAfter))
	args = append(args, diffArgsBefore...)
	args = append(args, from+rangeSeparator+to)
	args = append(args, diffArgsAfter...)
	env := make([]string, 0, len(hardenedEnv)+1)
	env = append(env, hardenedEnv...)
	env = append(env, ceilingVar+parent)
	return Command{
		Program: g.Program,
		Args:    args,
		Dir:     g.RepoRoot,
		Env:     env,
		// One byte of room beyond the limit, so that overflow is visible
		// even to a Runner that truncates instead of failing.
		MaxStdoutBytes: g.Limits.MaxInput + 1,
	}, nil
}

// safeRevision accepts the revision spellings a build needs (branch and tag
// names, remote-tracking names, object ids, HEAD~1, HEAD^2) and nothing
// that could change how git reads the range argument:
//
//	starts with a letter or digit    so it cannot be read as an option
//	letters, digits and . _ / ~ ^ -  only
//	no ".."                          so "a..b...c" cannot smuggle a range
//	at most 255 bytes
func safeRevision(r string) bool {
	if len(r) == 0 || len(r) > 255 || !isAlnum(r[0]) {
		return false
	}
	for i := 0; i < len(r); i++ {
		c := r[i]
		if isAlnum(c) || c == '_' || c == '/' || c == '~' || c == '^' || c == '-' {
			continue
		}
		if c == '.' && (i+1 == len(r) || r[i+1] != '.') {
			continue
		}
		return false
	}
	return true
}

func isAlnum(c byte) bool {
	return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')
}

// isAbsolute accepts a POSIX absolute path or a Windows drive path, on any
// host, so the same configuration check runs everywhere.
//
//	/usr/bin/git        yes
//	C:\Git\bin\git.exe  yes
//	C:/repo             yes
//	git, ./git, C:git   no
func isAbsolute(p string) bool {
	if len(p) > 0 && p[0] == '/' {
		return true
	}
	return len(p) >= 3 && isLetter(p[0]) && p[1] == ':' && (p[2] == '\\' || p[2] == '/')
}

// parentDir returns the directory above an absolute RepoRoot, for
// GIT_CEILING_DIRECTORIES. Git ignores a ceiling that is not a true
// ancestor of where it starts, so RepoRoot must already be clean, or the
// ceiling would silently do nothing:
//
//	/work/repo      /work
//	/repo           /
//	C:\work\repo    C:\work
//	C:\repo         C:\
//	/work/repo/     refused: a trailing separator
//	/work//repo     refused: an empty segment
//	/work/./repo    refused: a . or .. segment
//	/a:b/repo       refused: ":" and ";" separate ceiling lists
//	/               refused: a filesystem root has no parent
func parentDir(p string) (string, bool) {
	if !isAbsolute(p) {
		return "", false
	}
	root := 1 // the root is "/", or a drive such as C:\ (three bytes)
	if p[0] != '/' {
		root = 3
	}
	if len(p) <= root {
		return "", false
	}
	start := root
	for i := root; i <= len(p); i++ {
		if i < len(p) && !isSep(p[i]) {
			if p[i] == ':' || p[i] == ';' {
				return "", false
			}
			continue
		}
		if seg := p[start:i]; seg == "" || seg == "." || seg == ".." {
			return "", false
		}
		start = i + 1
	}
	i := len(p) - 1
	for !isSep(p[i]) {
		i--
	}
	if i < root {
		return p[:root], true
	}
	return p[:i], true
}

func isSep(c byte) bool { return c == '/' || c == '\\' }

// maxInt is the largest int; a MaxInput this large leaves no room for the
// one extra byte the Runner is given.
const maxInt = int(^uint(0) >> 1)

func isLetter(c byte) bool { return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') }
