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
// One more file rewrites ancestry and cannot be switched off: .git/shallow.
// So before the diff the adapter runs
//
//	git <the same global options> rev-parse --is-shallow-repository
//
// and refuses to answer for a shallow repository (ProblemShallowRepository).
//
// # When the two revisions share no history
//
// The port's question is "what changed on To since the point it shares with
// From?" (KILN19 §3). Two revisions with no common ancestor, such as an
// orphan branch, share no point, and git refuses FROM...TO outright. The
// port's answer for a store without ancestry is "compare with From itself",
// and the adapter gives the same answer here. Only when the diff has failed
// does it ask, with the same global options and environment,
//
//	git <the same global options> merge-base --end-of-options FROM TO
//
// and only if git says "no merge base" (exit status 1, no output, nothing on
// standard error) does it go on. That answer alone is not proof: before git
// 2.45, merge-base that cannot read a commit it walks prints "error: Could
// not read …" and also exits 1, as if the histories were unrelated. So the
// adapter next proves that both histories can be read to their roots,
//
//	git <the same global options> rev-list --count --end-of-options FROM TO --
//
// which must exit 0, print only a count and say nothing on standard error
// (a missing commit makes it exit 128: "Failed to traverse parents"). Only
// then does it run the direct comparison
//
//	git <the same global options> diff <the same diff options>
//	    --end-of-options FROM TO --
//
// Any other answer leaves the original failure standing, so an unknown
// revision or a missing object still ends in a Problem and the port falls
// back to "everything changed". The shallow check has already run, so a
// cut history never reaches this step: a shallow repository is refused
// before git is asked about a merge base at all.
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
	Step           Step     // which question this asks; a Runner need not look
	Program        string   // absolute path to git
	Args           []string // arguments, not including the program
	Dir            string   // absolute working directory
	Env            []string // the complete environment; nothing is inherited
	MaxStdoutBytes int      // fail rather than return more than this
}

// Step names which of the adapter's questions a Command asks. A real
// Runner runs every Command the same way and can ignore it; a scripted
// Runner (gittest) uses it to pick an answer.
type Step uint8

const (
	StepNone            Step = iota // never set on a Command the adapter makes
	StepShallowCheck                // is the repository shallow? (runs first)
	StepDiff                        // which paths changed since the shared point?
	StepSharedPoint                 // after a failed diff: do the revisions share a point?
	StepDirectDiff                  // when they share none: which paths differ from From?
	StepReadableHistory             // before the direct diff: can both histories be read?
)

// Result is what a finished process produced.
//
// Stdout is returned whatever the exit status (still bounded by
// MaxStdoutBytes): the adapter checks that a "no merge base" answer printed
// nothing, and a Runner that dropped the output of a failed run would make
// that check pass vacuously.
//
// Quiet reports that the Runner watched the process's standard error and saw
// nothing written to it. A Runner that does not watch must leave it false;
// the adapter then never treats an answer as proof that two histories are
// unrelated, and falls back instead.
type Result struct {
	Stdout   []byte
	ExitCode int
	Quiet    bool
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
// with q.From (or, when they share none, since q.From itself). It first
// checks that the repository is not shallow, and runs nothing at all if the
// configuration or the query is refused.
func (g Git) Changes(ctx context.Context, q sc.Query) (sc.ChangeSet, error) {
	diff, err := g.Command(q)
	if err != nil {
		return sc.ChangeSet{}, err
	}
	check, err := g.ShallowCheck()
	if err != nil {
		return sc.ChangeSet{}, err
	}
	answer, err := g.run(ctx, check)
	if err != nil {
		return sc.ChangeSet{}, err
	}
	switch string(answer) {
	case shallowNo:
	case shallowYes:
		return sc.ChangeSet{}, &Error{Problem: ProblemShallowRepository, Index: -1}
	default:
		return sc.ChangeSet{}, &Error{Problem: ProblemMalformedOutput, Index: -1}
	}
	out, err := g.run(ctx, diff)
	if isNonZeroExit(err) {
		out, err = g.whenUnrelated(ctx, q, err)
	}
	if err != nil {
		return sc.ChangeSet{}, err
	}
	changes, err := ParseNameStatus(out, g.Limits.MaxChanges)
	if err != nil {
		return sc.ChangeSet{}, err
	}
	set, err := sc.NewChangeSet(changes, g.Limits)
	if err != nil {
		return sc.ChangeSet{}, &Error{Problem: ProblemPathRefused, Index: -1, Err: err}
	}
	return set, nil
}

// whenUnrelated runs after the diff exited non-zero. If git shows that the
// two revisions share no point in history, it answers with the direct
// comparison; otherwise it returns diffErr unchanged.
//
//	merge-base              rev-list --count          what Changes returns
//	exit 1, no output,      exit 0, a count, quiet    the direct diff's answer
//	quiet                                             (or its failure)
//	exit 1, no output,      exit 128 (a commit        diffErr: a commit could
//	quiet                   cannot be read), noise,   not be read, so "no merge
//	                        anything but a count      base" proves nothing
//	exit 0 (a shared point) not run                   diffErr
//	exit 128, a run         not run                   diffErr: nothing shows
//	failure, output, noise                            the histories unrelated
func (g Git) whenUnrelated(ctx context.Context, q sc.Query, diffErr error) ([]byte, error) {
	probe, err := g.SharedPointCheck(q)
	if err != nil {
		return nil, diffErr
	}
	res, err := g.runRaw(ctx, probe)
	if err != nil || res.ExitCode != noSharedPointExit || len(res.Stdout) != 0 || !res.Quiet {
		return nil, diffErr
	}
	walk, err := g.HistoryCheck(q)
	if err != nil {
		return nil, diffErr
	}
	res, err = g.runRaw(ctx, walk)
	if err != nil || res.ExitCode != 0 || !res.Quiet || !isCount(res.Stdout) {
		return nil, diffErr
	}
	direct, err := g.DirectCommand(q)
	if err != nil {
		return nil, err
	}
	return g.run(ctx, direct)
}

// isCount reports whether out is exactly what rev-list --count prints: one
// or more decimal digits and a newline.
func isCount(out []byte) bool {
	if len(out) < 2 || out[len(out)-1] != '\n' {
		return false
	}
	for _, c := range out[:len(out)-1] {
		if c < '0' || c > '9' {
			return false
		}
	}
	return true
}

// isNonZeroExit reports whether err is the adapter's own report that git
// ran and exited non-zero: the one failure that can mean "no shared point".
func isNonZeroExit(err error) bool {
	e, ok := err.(*Error)
	return ok && e.Problem == ProblemNonZeroExit
}

// run starts cmd and returns its output, refusing any run that failed,
// exited non-zero, or filled the room it was given.
func (g Git) run(ctx context.Context, cmd Command) ([]byte, error) {
	res, err := g.Runner.Run(ctx, cmd)
	if err != nil {
		return nil, &Error{Problem: ProblemRunFailed, Index: -1, Err: err}
	}
	if res.ExitCode != 0 {
		return nil, &Error{Problem: ProblemNonZeroExit, Index: res.ExitCode}
	}
	if overflowed(res, cmd) {
		return nil, &Error{Problem: ProblemOutputTooLarge, Index: -1}
	}
	return res.Stdout, nil
}

// runRaw starts cmd and returns its result whatever the exit status,
// refusing only a run that failed or filled the room it was given.
func (g Git) runRaw(ctx context.Context, cmd Command) (Result, error) {
	res, err := g.Runner.Run(ctx, cmd)
	if err != nil {
		return Result{}, &Error{Problem: ProblemRunFailed, Index: -1, Err: err}
	}
	if overflowed(res, cmd) {
		return Result{}, &Error{Problem: ProblemOutputTooLarge, Index: -1}
	}
	return res, nil
}

// overflowed reports output that fills the room the Runner was given. The
// room is one byte more than any acceptable answer, so output that fills
// it means git said more than the limit allows, or a Runner truncated
// silently instead of failing. Either way the answer may be missing paths:
// refuse it.
func overflowed(res Result, cmd Command) bool { return len(res.Stdout) >= cmd.MaxStdoutBytes }

// Command returns the exact diff Changes would run for q, after checking
// the adapter's configuration and both revisions.
func (g Git) Command(q sc.Query) (Command, error) {
	return g.diffCommand(StepDiff, q)
}

// DirectCommand returns the exact diff Changes runs when q's revisions
// share no point in history: the same diff, comparing To with From itself.
func (g Git) DirectCommand(q sc.Query) (Command, error) {
	return g.diffCommand(StepDirectDiff, q)
}

// SharedPointCheck returns the exact command Changes runs after a failed
// diff, to learn whether q's revisions share a point in history.
func (g Git) SharedPointCheck(q sc.Query) (Command, error) {
	cmd, from, to, err := g.queryCommand(StepSharedPoint, q)
	if err != nil {
		return Command{}, err
	}
	cmd.Args = append(cmd.Args, sharedPointArgs...)
	cmd.Args = append(cmd.Args, from, to)
	cmd.MaxStdoutBytes = sharedPointMaxStdout
	return cmd, nil
}

// HistoryCheck returns the exact command Changes runs after git has said
// that q's revisions share no point, to prove that both histories can be
// read to their roots before the direct diff is trusted.
func (g Git) HistoryCheck(q sc.Query) (Command, error) {
	cmd, from, to, err := g.queryCommand(StepReadableHistory, q)
	if err != nil {
		return Command{}, err
	}
	cmd.Args = append(cmd.Args, historyArgs...)
	cmd.Args = append(cmd.Args, from, to)
	cmd.Args = append(cmd.Args, historyArgsAfter...)
	cmd.MaxStdoutBytes = historyMaxStdout
	return cmd, nil
}

// diffCommand builds the diff for step: FROM...TO for StepDiff, FROM TO
// for StepDirectDiff. Everything else about the two is identical.
func (g Git) diffCommand(step Step, q sc.Query) (Command, error) {
	cmd, from, to, err := g.queryCommand(step, q)
	if err != nil {
		return Command{}, err
	}
	cmd.Args = append(cmd.Args, diffArgsBefore...)
	if step == StepDirectDiff {
		cmd.Args = append(cmd.Args, from, to)
	} else {
		cmd.Args = append(cmd.Args, from+rangeSeparator+to)
	}
	cmd.Args = append(cmd.Args, diffArgsAfter...)
	// One byte of room beyond the limit, so that overflow is visible even
	// to a Runner that truncates instead of failing.
	cmd.MaxStdoutBytes = g.Limits.MaxInput + 1
	return cmd, nil
}

// queryCommand checks the configuration and both revisions, and returns
// the shared part of a command about q with the two revision tokens.
func (g Git) queryCommand(step Step, q sc.Query) (Command, string, string, error) {
	cmd, err := g.command(step)
	if err != nil {
		return Command{}, "", "", err
	}
	if !q.Valid() {
		return Command{}, "", "", &Error{Problem: ProblemIncompleteQuery, Index: -1}
	}
	from, to := q.From.Text(), q.To.Text()
	if !safeRevision(from) || !safeRevision(to) {
		return Command{}, "", "", &Error{Problem: ProblemInvalidRevision, Index: -1}
	}
	return cmd, from, to, nil
}

// ShallowCheck returns the exact command Changes runs first, to learn
// whether the repository is shallow, after checking the configuration.
func (g Git) ShallowCheck() (Command, error) {
	cmd, err := g.command(StepShallowCheck)
	if err != nil {
		return Command{}, err
	}
	cmd.Args = append(cmd.Args, shallowArgs...)
	cmd.MaxStdoutBytes = shallowMaxStdout
	return cmd, nil
}

// command checks the configuration and returns what every command shares:
// the program, the directory, the global options and a fresh copy of the
// hardened environment.
func (g Git) command(step Step) (Command, error) {
	env, err := Environment(g.RepoRoot)
	if err != nil || g.Runner == nil || !g.Limits.Valid() || g.Limits.MaxInput == maxInt || !isAbsolute(g.Program) {
		return Command{}, &Error{Problem: ProblemInvalidConfig, Index: -1}
	}
	args := make([]string, 0, len(globalArgs)+len(diffArgsBefore)+2+len(diffArgsAfter))
	args = append(args, globalArgs...)
	return Command{Step: step, Program: g.Program, Args: args, Dir: g.RepoRoot, Env: env}, nil
}

// Environment returns a fresh copy of the complete environment the adapter
// runs git with for the repository at repoRoot: the hardened variables (see
// hardenedEnv) and GIT_CEILING_DIRECTORIES set to repoRoot's parent.
// Nothing in it comes from the host.
//
//	Environment("/work/repo")
//	  → GIT_CONFIG_NOSYSTEM=1 … GIT_GRAFT_FILE=/dev/null
//	    GIT_CEILING_DIRECTORIES=/work
//	Environment("/work/repo/")  → ProblemInvalidConfig (see parentDir)
//
// It is exported for a composer that must still run git for a question the
// port cannot ask yet (the Go build tool's BUILD-front -G pass, CI-workflow
// patch and ls-files validators, issue #22197). Such a composer starts git
// with the same environment instead of keeping a second, drifting copy. The
// copy is the caller's: changing it changes no later answer.
//
// repoRoot must be absolute and clean, exactly as for Git.RepoRoot;
// anything else is a ProblemInvalidConfig error and no environment.
func Environment(repoRoot string) ([]string, error) {
	parent, ok := parentDir(repoRoot)
	if !ok {
		return nil, &Error{Problem: ProblemInvalidConfig, Index: -1}
	}
	env := make([]string, 0, len(hardenedEnv)+1)
	env = append(env, hardenedEnv...)
	return append(env, ceilingVar+parent), nil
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
