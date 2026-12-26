package source

import (
	"bytes"
	"context"
	"errors"
	"io"
	"io/fs"
	"os"
	"os/exec"
	"path/filepath"
	"strconv"
	"strings"
	"time"

	"github.com/adhithyan15/coding-adventures/code/programs/go/kiln/internal/envscrub"
)

// Git is a Source backed by a Git work tree.  It shells out to the `git`
// binary and NEVER through a shell: every argument is a separate element of
// the argv slice, so a filename or revision cannot be reinterpreted as shell
// syntax.  Lists are read with -z (NUL separated) because newlines, quotes and
// non-ASCII bytes are all legal in file names and git would otherwise quote
// them.
//
// Revision is the id of HEAD, which describes COMMITTED state.  A dirty work
// tree has the same Revision as its clean twin; Kiln keys come from file
// contents, never from Revision, so this only affects explanations.
type Git struct {
	dir string
	// bin and env pin the program and its WHOLE environment (before the fixed
	// hardening entries). Empty bin means the default: look "git" up on the
	// process PATH and run it with the process environment, minus credentials
	// and GIT_*.
	bin string
	env []string
	// timeout is the deadline of one call (zero: DefaultGitTimeout).
	timeout time.Duration
	tm      treeModes // lazily loaded index modes, see Describe
}

// NewGit returns a Source for the work tree at dir.
func NewGit(dir string) *Git { return &Git{dir: dir} }

// NewGitAt is NewGit with the git program fixed to bin (an absolute path) and
// its environment fixed to exactly env plus the entries of PinnedEnv. The
// recorder uses it (KILN04 4.8, H1 and M3): a lookup on the process PATH can find
// a `git` a BUILD planted in a directory the checkout is bound into, and the
// process environment can steer the dynamic loader (LD_PRELOAD, LD_LIBRARY_PATH
// with an empty entry, GCONV_PATH, LOCPATH...) into a library planted there; git
// would then run it, unsandboxed, with the recorder's privileges. An ALLOWLIST
// closes every such variable at once, including ones nobody has thought of. The
// child also starts in "/", not in the checkout (dir is passed with -C).
func NewGitAt(dir, bin string, env []string) *Git {
	return &Git{dir: dir, bin: bin, env: append([]string(nil), env...)}
}

// PinnedEnv are the fixed entries every pinned git gets, after the caller's. The
// recorder gives the same entries (plus ConfigEnv) to the build tool, which
// starts `git` itself with whatever environment it was given, so both paths use
// this one definition.
//
//   - GIT_CONFIG_NOSYSTEM and GIT_CONFIG_SYSTEM: no system configuration (two
//     spellings, for old and new git);
//   - GIT_CONFIG_GLOBAL=/dev/null: no global configuration either. Nothing Kiln
//     asks git needs one, and a user-level file is exactly the kind of input that
//     can change what a command means; a git too old to know the variable still
//     reads $HOME and $XDG_CONFIG_HOME, which the recorder keeps unwritable from
//     the sandbox (sandboxcfg.go, checkGitConfigUnwritable);
//   - the rest are the fixed hardening of gitEnv.
func PinnedEnv() []string {
	return []string{"GIT_CONFIG_NOSYSTEM=1", "GIT_CONFIG_SYSTEM=" + os.DevNull, "GIT_CONFIG_GLOBAL=" + os.DevNull,
		"GIT_OPTIONAL_LOCKS=0", "GIT_TERMINAL_PROMPT=0", "LC_ALL=C", "GIT_NO_REPLACE_OBJECTS=1", "GIT_NO_LAZY_FETCH=1"}
}

// run executes git in the work tree and returns stdout.
func (g *Git) run(args ...string) ([]byte, error) {
	full := append(gitHardening(), "-C", g.dir)
	full = append(full, args...)
	prog := "git"
	env := gitEnv(os.Environ())
	dir := ""
	if g.bin != "" {
		prog = g.bin
		env = append(append([]string(nil), g.env...), PinnedEnv()...)
		dir = string(os.PathSeparator) // never the checkout: see NewGitAt
	}
	// A deadline and a cap on what git may say. The recorder runs git over a
	// checkout a BUILD has just had its way with (a huge index, a repository whose
	// `fsck` takes forever): a git that never returns must not hold `collect`
	// (and the exclusive lock it holds) for ever, and one that prints without end
	// must not take the machine's memory. Exceeding the output cap is an ERROR,
	// never a truncation: half a listing is a different listing.
	timeout := g.timeout
	if timeout <= 0 {
		timeout = DefaultGitTimeout
	}
	ctx, cancel := context.WithTimeout(context.Background(), timeout)
	defer cancel()
	cmd := exec.CommandContext(ctx, prog, full...)
	cmd.Env, cmd.Dir = env, dir
	// A grandchild that kept a pipe open must not outlive the deadline either.
	cmd.WaitDelay = 5 * time.Second
	out := &limitedBuffer{max: MaxGitStdout, strict: true}
	errb := &limitedBuffer{max: MaxGitStderr}
	cmd.Stdout, cmd.Stderr = out, errb
	if err := cmd.Run(); err != nil {
		// A git that cannot be started is a *fs.PathError naming the program.
		if pe, ok := err.(*fs.PathError); ok {
			err = wrapPath(pe.Path, err)
		}
		if ctx.Err() != nil {
			err = wrapTimedOut(timeout, err)
		}
		return nil, wrapGit(args[0], err, strings.TrimSpace(errb.String()))
	}
	return out.b.Bytes(), nil
}

// DefaultGitTimeout bounds one git call (`fsck` of a large repository is the
// longest the recorder makes). MaxGitStdout and MaxGitStderr bound what is kept
// of its output.
const (
	DefaultGitTimeout       = 10 * time.Minute
	MaxGitStdout      int64 = 1 << 30
	MaxGitStderr      int64 = 1 << 20
)

// SetTimeout changes the deadline of every later call (zero: the default).
func (g *Git) SetTimeout(d time.Duration) { g.timeout = d }

// limitedBuffer keeps at most max bytes. When strict, one byte more is an error
// (which stops the copy, so git gets EPIPE and ends); otherwise the rest is
// dropped and a marker says so.
type limitedBuffer struct {
	b      bytes.Buffer
	max    int64
	strict bool
	cut    bool
}

func (l *limitedBuffer) Write(p []byte) (int, error) {
	room := l.max - int64(l.b.Len())
	if int64(len(p)) <= room {
		return l.b.Write(p)
	}
	if l.strict {
		return 0, errGitPrintedMore(l.max)
	}
	l.b.Write(p[:room])
	l.cut = true
	return len(p), nil // swallowed: the process must not block
}

func (l *limitedBuffer) String() string {
	if l.cut {
		return l.b.String() + msgTruncated
	}
	return l.b.String()
}

// Output runs one git subcommand in the work tree, with the same hardening
// and scrubbed environment as every other call here, and returns its stdout.
// It exists for internal/record, which needs plumbing (`ls-tree`, `ls-files
// --stage`, `config`) that Source has no reason to expose. There is no shell:
// each element of args is one argv element. A non-zero exit is an error that
// wraps the *exec.ExitError.
func (g *Git) Output(args ...string) ([]byte, error) { return g.run(args...) }

// gitHardening are options placed before every subcommand.  None is needed
// for correctness; each closes a way a repository's own configuration could
// run code or reach out:
//
//	--no-pager                 never spawn a pager
//	core.fsmonitor=false       a repo config could name a program to run
//	core.hooksPath=<null>      no hooks, whatever the repo says
//	protocol.file.allow=never  no local-file transport from submodule tricks
//
// The null device is os.DevNull ("/dev/null" or "NUL").  `--end-of-options` is
// deliberately not used: older gits lack it, and the two places a caller's
// text reaches git are already safe (a leading "-" is rejected, and the text
// is first resolved to a hex object id, then `--` precedes pathspecs).
func gitHardening() []string {
	args := []string{"--no-pager",
		// `git replace` refs make an object id name different content. Every
		// id Kiln reads from git must mean what its hash says.
		"--no-replace-objects"}
	for _, kv := range hardeningConfig {
		args = append(args, "-c", kv[0]+"="+kv[1])
	}
	return args
}

// hardeningConfig are the configuration values Kiln's own git calls pass as
// `-c`, and ConfigEnv passes to a git it does not start itself.
var hardeningConfig = [][2]string{
	{"core.fsmonitor", "false"},
	{"core.hooksPath", os.DevNull},
	{"protocol.file.allow", "never"},
}

// ConfigEnv is hardeningConfig as GIT_CONFIG_COUNT / GIT_CONFIG_KEY_n /
// GIT_CONFIG_VALUE_n entries (git 2.31 and later), for programs that run `git`
// with the environment they are given and cannot be handed `-c` flags: the
// build tool. An older git ignores them; the rest of the recorder's defences
// (the null global and system configuration, no hooks path in the checkout's own
// config that a BUILD could write: `.git` is masked in the sandbox) still hold.
func ConfigEnv() []string {
	out := []string{"GIT_CONFIG_COUNT=" + strconv.Itoa(len(hardeningConfig))}
	for i, kv := range hardeningConfig {
		out = append(out, "GIT_CONFIG_KEY_"+strconv.Itoa(i)+"="+kv[0], "GIT_CONFIG_VALUE_"+strconv.Itoa(i)+"="+kv[1])
	}
	return out
}

// gitEnv builds git's environment: the caller's, minus credentials
// (ScrubSecrets), minus EVERY GIT_* variable, plus a few fixed ones.
//
// Why drop all GIT_*: GIT_DIR, GIT_WORK_TREE, GIT_INDEX_FILE, GIT_EXEC_PATH,
// GIT_SSH_COMMAND, GIT_CONFIG_* and friends can each redirect git to other
// files or make it run another program.  The only selector Kiln wants is the
// explicit `-C <dir>`, so no GIT_* variable is whitelisted.
func gitEnv(environ []string) []string {
	out := []string{}
	for _, e := range envscrub.Scrub(environ) {
		name := strings.ToUpper(envscrub.EntryName(e))
		if strings.HasPrefix(name, "GIT_") || name == "LC_ALL" {
			continue
		}
		out = append(out, e)
	}
	// GIT_NO_REPLACE_OBJECTS is the environment spelling of --no-replace-objects
	// (belt and braces); GIT_NO_LAZY_FETCH stops a partial clone from reaching
	// the network to fill in a missing object.
	return append(out, "GIT_CONFIG_NOSYSTEM=1", "GIT_OPTIONAL_LOCKS=0", "GIT_TERMINAL_PROMPT=0", "LC_ALL=C",
		"GIT_NO_REPLACE_OBJECTS=1", "GIT_NO_LAZY_FETCH=1")
}

// splitNUL splits NUL-terminated output into its records.
func splitNUL(b []byte) []string {
	out := []string{}
	for _, f := range bytes.Split(b, []byte{0}) {
		if len(f) > 0 {
			out = append(out, string(f))
		}
	}
	return out
}

// Files lists tracked files (`git ls-files -z`) under root matching patterns.
func (g *Git) Files(root string, patterns []string) ([]string, error) {
	out, err := g.run("ls-files", "-z", "--")
	if err != nil {
		return nil, err
	}
	return filter(splitNUL(out), root, patterns)
}

// Open opens a regular file of the work tree.
func (g *Git) Open(path string) (io.ReadCloser, error) { return openRegular(g.dir, path) }

// Revision returns `git rev-parse HEAD`.
func (g *Git) Revision() (string, error) {
	out, err := g.run("rev-parse", "HEAD")
	if err != nil {
		return "", err
	}
	return strings.TrimSpace(string(out)), nil
}

// validRevisionText rejects text that could be mistaken for an option or
// that has no business in a revision name.  The leading "-" check is the
// option-injection defence ("--output=/x" would otherwise be taken by git as
// a flag); ".." would let a caller smuggle a range.
func validRevisionText(s string) error {
	if s == "" {
		return errors.New(msgEmptyRevision)
	}
	if s[0] == '-' {
		return errRevisionOption(s)
	}
	if strings.Contains(s, "..") {
		return errRevisionRange(s)
	}
	for _, r := range s {
		if r < 0x20 || r == 0x7f || r == ' ' {
			return errRevisionControl(s)
		}
	}
	return nil
}

// Changed lists files changed between since and HEAD, using the
// three-dot form (changes on this side since the merge base), exactly what a
// pull request shows.  A revision git cannot resolve yields known=false, not
// an error: Changed only explains results and never decides correctness.
func (g *Git) Changed(since string) ([]string, bool, error) {
	if err := validRevisionText(since); err != nil {
		return nil, false, err
	}
	// Resolve to a full object id first.  After this the text handed to
	// `diff` is hex that git itself produced.
	out, err := g.run("rev-parse", "--verify", "--quiet", since+"^{commit}")
	if err != nil {
		return nil, false, nil
	}
	id := strings.TrimSpace(string(out))
	out, err = g.run("diff", "--name-only", "-z", id+"...HEAD", "--")
	if err != nil {
		return nil, false, nil // e.g. no merge base: unknown, not fatal
	}
	paths := splitNUL(out)
	for _, p := range paths {
		if err := checkSourcePath(p); err != nil {
			return nil, false, err
		}
	}
	sortStrings(paths)
	return paths, true, nil
}

// openRegular opens dir/path if and only if it is a regular file inside dir.
// It uses os.Root, so the kernel-level lookup refuses ".." and any symlink
// that leaves dir atomically (no check-then-open window), then insists the
// leaf is not itself a symlink and that the opened HANDLE is a regular file
// (so a FIFO or device swapped in later is refused).
func openRegular(dir, path string) (io.ReadCloser, error) {
	root, err := os.OpenRoot(dir)
	if err != nil {
		return nil, wrapPath(dir, err)
	}
	defer root.Close()
	return openRegularIn(root, path)
}

// regularRoot is the part of *os.Root that opening a regular file needs.
type regularRoot interface {
	Lstat(name string) (fs.FileInfo, error)
	Open(name string) (*os.File, error)
}

// sourceFile is the handle openRegularIn gives out.  An *os.File names
// itself by root directory plus path, raw, in every Read and Close error, so
// those two are passed through wrapPath.  Only Read and Close are offered:
// embedding the *os.File would also promote WriteTo, which io.Copy prefers
// and which would skip Read.
type sourceFile struct {
	f    *os.File
	path string // repo-relative, as the caller asked for it
}

func (s *sourceFile) Read(p []byte) (int, error) {
	n, err := s.f.Read(p)
	return n, wrapPath(s.path, err) // io.EOF is passed on untouched
}

func (s *sourceFile) Close() error { return wrapPath(s.path, s.f.Close()) }

func openRegularIn(root regularRoot, path string) (io.ReadCloser, error) {
	if err := checkSourcePath(path); err != nil {
		return nil, err
	}
	name := filepath.FromSlash(path)
	fi, err := root.Lstat(name)
	if err != nil {
		return nil, wrapPath(path, err)
	}
	if !fi.Mode().IsRegular() {
		return nil, errNotRegularNoLink(path)
	}
	f, err := root.Open(name)
	if err != nil {
		return nil, wrapPath(path, err)
	}
	hi, err := f.Stat()
	if err != nil || !hi.Mode().IsRegular() {
		f.Close()
		return nil, errNotRegularFile(path)
	}
	return &sourceFile{f: f, path: path}, nil
}
