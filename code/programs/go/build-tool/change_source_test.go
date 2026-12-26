package main

// Tests for the composer's wiring of change detection (change_source.go).

import (
	"bytes"
	"errors"
	"os"
	"os/exec"
	"path/filepath"
	"runtime"
	"slices"
	"strings"
	"testing"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitdiff"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitrunner"
)

func withLookPath(t *testing.T, fake func(string) (string, error)) {
	t.Helper()
	saved := lookPath
	lookPath = fake
	t.Cleanup(func() { lookPath = saved })
}

// realTemp is a fresh temporary directory with every symlink in its path
// resolved. macOS's /var is a link to /private/var, and Windows runners
// spell the temp directory with an 8.3 short name; resolveGit returns
// resolved paths, so tests compare against resolved paths.
func realTemp(t *testing.T) string {
	t.Helper()
	dir, err := filepath.EvalSymlinks(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	return dir
}

// mkdirs creates a directory and its parents.
func mkdirs(t *testing.T, path string) {
	t.Helper()
	if err := os.MkdirAll(path, 0o755); err != nil {
		t.Fatal(err)
	}
}

// touch creates an empty file, and its directories, at path.
func touch(t *testing.T, path string) string {
	t.Helper()
	if err := os.MkdirAll(filepath.Dir(path), 0o755); err != nil {
		t.Fatal(err)
	}
	if err := os.WriteFile(path, nil, 0o755); err != nil {
		t.Fatal(err)
	}
	return path
}

// The composer picks the git adapter, an absolute git and the build tool's
// Runner; gitdiff sees only the port.
func TestNewChangeSourceAssemblesTheGitAdapter(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	if err := os.MkdirAll(repo, 0o755); err != nil {
		t.Fatal(err)
	}
	// An absolute path outside the repo on every platform: a POSIX
	// spelling such as /opt/tools/git is relative to the current drive on
	// Windows, and filepath.Abs turns it into D:\opt\tools\git there.
	git := touch(t, filepath.Join(tmp, "tools", "git"))
	withLookPath(t, func(string) (string, error) { return git, nil })
	var diag bytes.Buffer
	src := newChangeSource(newHostGit(repo), repo, &diag)
	adapter, ok := src.Provider.(gitadapter.Git)
	if !ok {
		t.Fatalf("provider = %T, want gitadapter.Git", src.Provider)
	}
	runner, ok := adapter.Runner.(gitrunner.Runner)
	if !ok || runner.Diagnostics != &diag {
		t.Fatalf("runner = %#v", adapter.Runner)
	}
	if adapter.Program != git || adapter.RepoRoot != repo || adapter.Limits != sc.DefaultLimits() || src.Recorder == nil {
		t.Fatalf("adapter = %+v, recorder %v", adapter, src.Recorder)
	}
	// The -G pass gets the same program, and the adapter's environment.
	env, err := gitadapter.Environment(repo)
	if err != nil || src.Git.Program != git || !slices.Equal(src.Git.Env, env) {
		t.Fatalf("Source.Git = %+v, want %s with %q (%v)", src.Git, git, env, err)
	}
}

// Issue #22197: the run's one git is built from nothing. An inherited
// GIT_DIR, GIT_INDEX_FILE or GIT_CONFIG_PARAMETERS is not in it.
func TestNewHostGitBuildsTheEnvironmentFromNothing(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	if err := os.MkdirAll(repo, 0o755); err != nil {
		t.Fatal(err)
	}
	git := touch(t, filepath.Join(tmp, "tools", "git"))
	withLookPath(t, func(string) (string, error) { return git, nil })
	t.Setenv("GIT_DIR", filepath.Join(tmp, "elsewhere", ".git"))
	t.Setenv("GIT_INDEX_FILE", filepath.Join(tmp, "elsewhere", "index"))
	t.Setenv("GIT_CONFIG_PARAMETERS", "'core.fsmonitor'='x'")
	got := newHostGit(repo)
	env, err := gitadapter.Environment(repo)
	if err != nil || got.Program != git || !slices.Equal(got.Env, env) {
		t.Fatalf("newHostGit = %+v, want %s with %q (%v)", got, git, env, err)
	}
	for _, kv := range got.Environment() {
		if strings.HasPrefix(kv, "GIT_DIR=") || strings.HasPrefix(kv, "GIT_INDEX_FILE=") || strings.HasPrefix(kv, "GIT_CONFIG_PARAMETERS=") {
			t.Errorf("%s reached git's environment", kv)
		}
	}
	// No trustworthy git: the zero Git, which fails every pass closed.
	withLookPath(t, func(string) (string, error) { return "", exec.ErrNotFound })
	if got := newHostGit(repo); got.Program != "" || got.Env != nil {
		t.Errorf("no git on PATH gave %+v", got)
	}
}

// No trustworthy git means no provider: detection reports "no provider"
// and the run falls back to building more, as a failed git diff always did.
// The files exist, so each case is refused by the inside check, not by a
// path that fails to resolve.
func TestNoTrustworthyGitMeansNoProvider(t *testing.T) {
	repo := filepath.Join(realTemp(t), "repo")
	inside := touch(t, filepath.Join(repo, "tools", "git"))
	cases := map[string]func(string) (string, error){
		"git not on PATH":      func(string) (string, error) { return "", exec.ErrNotFound },
		"git inside the repo":  func(string) (string, error) { return inside, nil },
		"the repo root itself": func(string) (string, error) { return repo, nil },
		// Refused on every disk: on a case-insensitive one it is the
		// planted git; on a case-sensitive one it does not resolve.
		"case-folded inside":      func(string) (string, error) { return strings.ToUpper(inside), nil },
		"relative PATH entry (.)": func(string) (string, error) { return "", exec.ErrDot },
	}
	for name, fake := range cases {
		withLookPath(t, fake)
		src := newChangeSource(newHostGit(repo), repo, nil)
		if src.Provider != nil || src.Git.Program != "" {
			t.Errorf("%s: provider %T, want none", name, src.Provider)
			continue
		}
		files, statuses, err := detectChanges(src, repo, "base")
		var diffErr *gitdiff.DiffError
		if files != nil || statuses != nil || !errors.As(err, &diffErr) || diffErr.Outcome != sc.NoProvider {
			t.Errorf("%s: %v %v %v, want no answer (no provider)", name, files, statuses, err)
		}
	}
}

// resolveGitWith runs resolveGit with lookPath answering found.
func resolveGitWith(t *testing.T, found, repoRoot string) (string, bool) {
	t.Helper()
	withLookPath(t, func(string) (string, error) { return found, nil })
	return resolveGit(repoRoot)
}

// Issue #22197: a git that is a symlink into the repository is refused.
// Its spelling lies outside the repository; the file it reaches does not.
func TestResolveGitRefusesASymlinkIntoTheRepository(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	planted := touch(t, filepath.Join(repo, "tools", "git"))
	link := filepath.Join(tmp, "bin", "git")
	if err := os.MkdirAll(filepath.Dir(link), 0o755); err != nil {
		t.Fatal(err)
	}
	symlinkOrSkip(t, planted, link)
	if insideDir(link, repo) {
		t.Fatal("the link's spelling is inside the repository; the test proves nothing")
	}
	if program, ok := resolveGitWith(t, link, repo); ok {
		t.Fatalf("resolveGit accepted %s, a symlink to %s", program, planted)
	}
}

// Issue #22197: a git reached through a PATH entry whose parent is a
// symlink into the repository is refused.
func TestResolveGitRefusesASymlinkedParentDirectory(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	touch(t, filepath.Join(repo, "tools", "git"))
	alias := filepath.Join(tmp, "alias")
	symlinkOrSkip(t, repo, alias)
	found := filepath.Join(alias, "tools", "git")
	if program, ok := resolveGitWith(t, found, repo); ok {
		t.Fatalf("resolveGit accepted %s, inside the repository through a symlinked parent", program)
	}
}

// An alias outside the repository can lead into it: /x/link -> repo, PATH
// /x/link/bin, and repo/bin/git a symlink to a program outside. Neither the
// found spelling nor the resolved file is inside the repository, but the
// found file's directory is. Found by the Perl port's security review
// (#22401).
func TestResolveGitRefusesAnOutsideAliasIntoTheRepository(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	real := touch(t, filepath.Join(tmp, "opt", "bin", "git"))
	if err := os.MkdirAll(filepath.Join(repo, "bin"), 0o755); err != nil {
		t.Fatal(err)
	}
	symlinkOrSkip(t, real, filepath.Join(repo, "bin", "git"))
	link := filepath.Join(tmp, "link")
	symlinkOrSkip(t, repo, link)
	found := filepath.Join(link, "bin", "git")
	if program, ok := resolveGitWith(t, found, repo); ok {
		t.Fatalf("resolveGit accepted %s, found in the repository through %s", program, link)
	}
	// Control: the same program found outside is accepted.
	if program, ok := resolveGitWith(t, real, repo); !ok || program != real {
		t.Fatalf("resolveGit(%s) = %q, %v; want the program itself", real, program, ok)
	}
}

// The PATH directory under an outside alias is itself a symlink out:
// /x/link → repo, PATH /x/link/out, repo/out → /tmp/elsewhere holding git.
// The found directory resolves outside; the name "out" is read from the
// repository, so the repository chose it.
func TestResolveGitRefusesASymlinkedDirectoryUnderAnAlias(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	if err := os.MkdirAll(repo, 0o755); err != nil {
		t.Fatal(err)
	}
	elsewhere := filepath.Join(tmp, "elsewhere")
	real := touch(t, filepath.Join(elsewhere, "git"))
	symlinkOrSkip(t, elsewhere, filepath.Join(repo, "out"))
	symlinkOrSkip(t, repo, filepath.Join(tmp, "link"))
	symlinkOrSkip(t, filepath.Join(tmp, "link"), filepath.Join(tmp, "link2"))
	for _, found := range []string{
		filepath.Join(tmp, "link", "out", "git"),
		filepath.Join(tmp, "link2", "out", "git"), // two hops on the alias
	} {
		if program, ok := resolveGitWith(t, found, repo); ok {
			t.Errorf("resolveGit accepted %s, found as %s", program, found)
		}
	}
	if program, ok := resolveGitWith(t, real, repo); !ok || program != real {
		t.Fatalf("control: resolveGit(%s) = %q, %v", real, program, ok)
	}
}

// A chain that passes through the repository part-way and ends outside it:
// /opt/bin/git → repo/tools/git → /tmp/elsewhere/git. The middle hop is the
// repository's, so it chose the program.
func TestResolveGitRefusesAChainThroughTheRepository(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	real := touch(t, filepath.Join(tmp, "elsewhere", "git"))
	if err := os.MkdirAll(filepath.Join(repo, "tools"), 0o755); err != nil {
		t.Fatal(err)
	}
	symlinkOrSkip(t, real, filepath.Join(repo, "tools", "git"))
	if err := os.MkdirAll(filepath.Join(tmp, "opt", "bin"), 0o755); err != nil {
		t.Fatal(err)
	}
	found := filepath.Join(tmp, "opt", "bin", "git")
	symlinkOrSkip(t, filepath.Join(repo, "tools", "git"), found)
	if program, ok := resolveGitWith(t, found, repo); ok {
		t.Fatalf("resolveGit accepted %s through a hop in the repository", program)
	}
}

func TestWalksOutside(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	if err := os.MkdirAll(filepath.Join(repo, "sub"), 0o755); err != nil {
		t.Fatal(err)
	}
	real := touch(t, filepath.Join(tmp, "opt", "git"))
	inside := func(dir string) (bool, error) { return insideDir(dir, repo), nil }
	if !walksOutside(real, inside) {
		t.Error("a plain outside path was refused")
	}
	// ".." after a hop climbs from the link's target, not its spelling:
	// /tmp/up → repo/sub, so /tmp/up/../../opt/git is tmp/opt/git, read
	// through repo (refused), not /opt/git.
	symlinkOrSkip(t, filepath.Join(repo, "sub"), filepath.Join(tmp, "up"))
	if walksOutside(filepath.Join(tmp, "up", "..", "..", "opt", "git"), inside) {
		t.Error("a path climbing out of the repository through .. was accepted")
	}
	// A loop never ends: refused at the hop limit.
	symlinkOrSkip(t, filepath.Join(tmp, "b"), filepath.Join(tmp, "a"))
	symlinkOrSkip(t, filepath.Join(tmp, "a"), filepath.Join(tmp, "b"))
	if walksOutside(filepath.Join(tmp, "a", "git"), inside) {
		t.Error("a symlink loop was accepted")
	}
	// Errors refuse.
	if walksOutside(filepath.Join(tmp, "missing", "git"), inside) {
		t.Error("a missing path was accepted")
	}
	failing := func(string) (bool, error) { return false, os.ErrPermission }
	if walksOutside(real, failing) {
		t.Error("an inside check that cannot answer was accepted")
	}
}

// A submodule: the root has a .git file and the checkout around it a .git
// directory. A git elsewhere in the outer checkout is as planted as one in
// the root (#22382).
func TestResolveGitRefusesAGitElsewhereInTheOuterCheckout(t *testing.T) {
	tmp := realTemp(t)
	outer := filepath.Join(tmp, "outer")
	sub := filepath.Join(outer, "sub")
	mkdirs(t, filepath.Join(outer, ".git"))
	touch(t, filepath.Join(sub, ".git"))
	planted := touch(t, filepath.Join(outer, "tools", "git"))
	real := touch(t, filepath.Join(tmp, "opt", "git"))
	if program, ok := resolveGitWith(t, planted, sub); ok {
		t.Fatalf("resolveGit accepted %s for the submodule %s", program, sub)
	}
	if program, ok := resolveGitWith(t, real, sub); !ok || program != real {
		t.Fatalf("control: resolveGit(%s) = %q, %v", real, program, ok)
	}
}

// --root names a directory with no .git of its own.
func TestResolveGitRefusesForASubdirectoryRoot(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	root := filepath.Join(repo, "code")
	mkdirs(t, filepath.Join(repo, ".git"))
	mkdirs(t, root)
	planted := touch(t, filepath.Join(repo, "tools", "git"))
	real := touch(t, filepath.Join(tmp, "opt", "git"))
	if program, ok := resolveGitWith(t, planted, root); ok {
		t.Fatalf("resolveGit accepted %s for the root %s", program, root)
	}
	if program, ok := resolveGitWith(t, real, root); !ok || program != real {
		t.Fatalf("control: resolveGit(%s) = %q, %v", real, program, ok)
	}
}

// The root is a symlink inside another checkout: a git in that checkout is
// refused although the resolved root is elsewhere.
func TestResolveGitRefusesTheCheckoutAroundTheRootAsGiven(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	mkdirs(t, repo)
	holder := filepath.Join(tmp, "holder")
	mkdirs(t, filepath.Join(holder, ".git"))
	link := filepath.Join(holder, "link")
	symlinkOrSkip(t, repo, link)
	planted := touch(t, filepath.Join(holder, "tools", "git"))
	real := touch(t, filepath.Join(tmp, "opt", "git"))
	if program, ok := resolveGitWith(t, planted, link); ok {
		t.Fatalf("resolveGit accepted %s for the root %s", program, link)
	}
	if program, ok := resolveGitWith(t, real, link); !ok || program != real {
		t.Fatalf("control: resolveGit(%s) = %q, %v", real, program, ok)
	}
}

// Each question, for each path it is asked about, is enough to refuse.
func TestEverySpellingAndIdentityCheckRefusesOnItsOwn(t *testing.T) {
	const found, program, home = "/a/found", "/b/program", "/c/home"
	never := func(string) bool { return false }
	neverSame := func(string) (bool, error) { return false, nil }
	if !endsOutside(found, program, home, never, neverSame) {
		t.Fatal("control: nothing inside")
	}
	for _, only := range []string{found, program, home} {
		if endsOutside(found, program, home, func(p string) bool { return p == only }, neverSame) {
			t.Errorf("spelled inside %s was accepted", only)
		}
	}
	for _, only := range []string{program, home} {
		if endsOutside(found, program, home, never, func(p string) (bool, error) { return p == only, nil }) {
			t.Errorf("the same file as inside, %s, was accepted", only)
		}
		unanswerable := func(p string) (bool, error) {
			if p == only {
				return false, os.ErrPermission
			}
			return false, nil
		}
		if endsOutside(found, program, home, never, unanswerable) {
			t.Errorf("an unanswerable %s was accepted", only)
		}
	}
}

// A search directory whose name differs from the repository's only in case,
// and is a symlink elsewhere: the walk reads no name from a directory that
// looks like the repository and the resolved file is outside, so only the
// check on the path as found refuses.
func TestResolveGitSpellingCheckOnTheFoundPathRefusesOnItsOwn(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	mkdirs(t, repo)
	real := touch(t, filepath.Join(tmp, "opt", "git"))
	alias := filepath.Join(tmp, "Repo")
	// A case-insensitive disk cannot hold "repo" and "Repo" side by side.
	if _, err := os.Lstat(alias); err == nil {
		t.Skip("case-insensitive file system")
	}
	symlinkOrSkip(t, filepath.Dir(real), alias)
	if program, ok := resolveGitWith(t, filepath.Join(alias, "git"), repo); ok {
		t.Fatalf("resolveGit accepted %s found under %s", program, alias)
	}
	other := filepath.Join(tmp, "other")
	symlinkOrSkip(t, filepath.Dir(real), other)
	if program, ok := resolveGitWith(t, filepath.Join(other, "git"), repo); !ok || program != real {
		t.Fatalf("control: resolveGit = %q, %v", program, ok)
	}
}

func TestRepositoriesAbove(t *testing.T) {
	tmp := realTemp(t)
	outer := filepath.Join(tmp, "outer")
	inner := filepath.Join(outer, "inner")
	mkdirs(t, inner)
	check := func(want ...string) {
		t.Helper()
		if got := repositoriesAbove(inner); !slices.Equal(got, want) {
			t.Fatalf("repositoriesAbove(%s) = %q, want %q", inner, got, want)
		}
	}
	check(inner) // no .git anywhere: the start alone
	mkdirs(t, filepath.Join(outer, ".git"))
	check(outer)
	touch(t, filepath.Join(inner, ".git"))
	check(inner, outer)
}

// A relative PATH entry that really reaches a git: the working directory
// holds one, outside the repository, and PATH is ".". The real lookPath
// answers it with exec.ErrDot and a relative path; resolveGit must refuse,
// not make the path absolute and accept it. (The exec.ErrDot fake above
// returns no path at all, so it cannot show this.)
func TestResolveGitRefusesAReachableRelativeEntry(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	mkdirs(t, repo)
	cwd := filepath.Join(tmp, "cwd")
	name := "git"
	if runtime.GOOS == "windows" {
		name = "git.exe"
	}
	real := touch(t, filepath.Join(cwd, name))
	t.Chdir(cwd)
	// Go's own switch (execerrdot=0) would drop the error; keep the default.
	t.Setenv("GODEBUG", "execerrdot=1")
	t.Setenv("PATH", ".")
	found, err := exec.LookPath("git")
	if !errors.Is(err, exec.ErrDot) || filepath.IsAbs(found) {
		t.Fatalf("control: LookPath = %q, %v; want a relative path and ErrDot", found, err)
	}
	if program, ok := resolveGit(repo); ok {
		t.Fatalf("resolveGit accepted %s through PATH=.", program)
	}
	// Control: the same file named by an absolute entry is accepted.
	t.Setenv("PATH", cwd)
	if program, ok := resolveGit(repo); !ok || program != real {
		t.Fatalf("control: resolveGit = %q, %v; want %s", program, ok, real)
	}
}

// A relative repository root still compares: the root as given is made
// absolute before the spelling checks.
func TestResolveGitRelativeRootSeesAPlantedSymlinkOut(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	real := touch(t, filepath.Join(tmp, "opt", "bin", "git"))
	if err := os.MkdirAll(filepath.Join(repo, "bin"), 0o755); err != nil {
		t.Fatal(err)
	}
	planted := filepath.Join(repo, "bin", "git")
	symlinkOrSkip(t, real, planted)
	t.Chdir(repo)
	if program, ok := resolveGitWith(t, planted, "."); ok {
		t.Fatalf("resolveGit accepted %s, planted in the repository", program)
	}
}

// The repository root may itself be spelled through a symlink. A git
// inside the place it names is still refused.
func TestResolveGitRefusesAGitInsideASymlinkedRoot(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	planted := touch(t, filepath.Join(repo, "tools", "git"))
	rootLink := filepath.Join(tmp, "checkout")
	symlinkOrSkip(t, repo, rootLink)
	if program, ok := resolveGitWith(t, planted, rootLink); ok {
		t.Fatalf("resolveGit accepted %s inside %s (a link to %s)", program, rootLink, repo)
	}
}

// Every path that cannot be resolved refuses: a git that is not there, a
// dangling symlink, a repository root that is not there.
func TestResolveGitFailsClosedWhenAPathCannotBeResolved(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	if err := os.MkdirAll(repo, 0o755); err != nil {
		t.Fatal(err)
	}
	outside := touch(t, filepath.Join(tmp, "bin", "git"))
	if program, ok := resolveGitWith(t, filepath.Join(tmp, "missing", "git"), repo); ok {
		t.Errorf("missing git accepted as %s", program)
	}
	if program, ok := resolveGitWith(t, outside, filepath.Join(tmp, "no-such-repo")); ok {
		t.Errorf("unresolvable repository root accepted, with git %s", program)
	}
	dangling := filepath.Join(tmp, "dangling-git")
	symlinkOrSkip(t, filepath.Join(tmp, "nowhere"), dangling)
	if program, ok := resolveGitWith(t, dangling, repo); ok {
		t.Errorf("dangling symlink accepted as %s", program)
	}
}

// /work/repo2 is a sibling of /work/repo, not inside it: the check is on
// whole path components, not a bare string prefix. And a git outside the
// repository is returned resolved, so what runs is what was checked.
func TestResolveGitSiblingAndResolvedProgram(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	if err := os.MkdirAll(repo, 0o755); err != nil {
		t.Fatal(err)
	}
	sibling := touch(t, filepath.Join(tmp, "repo2", "git"))
	if program, ok := resolveGitWith(t, sibling, repo); !ok || program != sibling {
		t.Errorf("resolveGit(%s) beside %s = %q, %v; want the sibling's git", sibling, repo, program, ok)
	}
	// And the other way round: /work/repo is not inside /work/repo2.
	inRepo := touch(t, filepath.Join(repo, "git"))
	if program, ok := resolveGitWith(t, inRepo, filepath.Join(tmp, "repo2")); !ok || program != inRepo {
		t.Errorf("resolveGit(%s) for repo2 = %q, %v", inRepo, program, ok)
	}
	link := filepath.Join(tmp, "bin", "git")
	if err := os.MkdirAll(filepath.Dir(link), 0o755); err != nil {
		t.Fatal(err)
	}
	symlinkOrSkip(t, sibling, link)
	if program, ok := resolveGitWith(t, link, repo); !ok || program != sibling {
		t.Errorf("resolveGit(%s → %s) = %q, %v; want the resolved target", link, sibling, program, ok)
	}
}

// sharesDirWith compares file-system objects, not spellings: an alias of
// the repository that no string comparison recognises is still the
// repository. (A symlink stands in here for what a test cannot make
// without privileges: a bind mount, a subst drive, another case or
// Unicode spelling on a case-insensitive disk.)
func TestSharesDirWithComparesIdentity(t *testing.T) {
	tmp := realTemp(t)
	repo := filepath.Join(tmp, "repo")
	touch(t, filepath.Join(repo, "tools", "git"))
	outside := touch(t, filepath.Join(tmp, "bin", "git"))
	alias := filepath.Join(tmp, "alias")
	symlinkOrSkip(t, repo, alias)
	aliased := filepath.Join(alias, "tools", "git")
	if insideDir(aliased, repo) {
		t.Fatal("the alias's spelling is inside the repository; the test proves nothing")
	}
	if inside, err := sharesDirWith(aliased, repo); err != nil || !inside {
		t.Errorf("sharesDirWith(%s, %s) = %v, %v; want inside", aliased, repo, inside, err)
	}
	if inside, err := sharesDirWith(outside, repo); err != nil || inside {
		t.Errorf("sharesDirWith(%s, %s) = %v, %v; want outside", outside, repo, inside, err)
	}
	if _, err := sharesDirWith(filepath.Join(tmp, "missing", "git"), repo); err == nil {
		t.Error("sharesDirWith answered for a missing program")
	}
	if _, err := sharesDirWith(outside, filepath.Join(tmp, "missing")); err == nil {
		t.Error("sharesDirWith answered for a missing root")
	}
}

func TestInsideDir(t *testing.T) {
	if runtime.GOOS == "windows" {
		t.Skip("POSIX spellings")
	}
	for _, c := range []struct {
		path, dir string
		want      bool
	}{
		{"/work/repo/tools/git", "/work/repo", true},
		{"/work/repo", "/work/repo", true},
		{"/work/Repo/git", "/work/repo", true},
		{"/work/repo2/git", "/work/repo", false},
		{"/work/repo2", "/work/repo", false},
		{"/work/repo", "/work/repo2", false},
		{"/usr/bin/git", "/work/repo", false},
		{"/work/git", "/work/repo", false},
		{"/anything", "/", true},
	} {
		if got := insideDir(c.path, c.dir); got != c.want {
			t.Errorf("insideDir(%q, %q) = %v, want %v", c.path, c.dir, got, c.want)
		}
	}
}

// End to end through the real git: an answer, and git's own complaint on
// the diagnostics writer when the base is unknown.
func TestDetectChangesThroughRealGit(t *testing.T) {
	if _, err := exec.LookPath("git"); err != nil {
		t.Skip("git is not installed")
	}
	root := t.TempDir()
	run := func(args ...string) {
		t.Helper()
		cmd := exec.Command("git", append([]string{"-c", "user.name=T", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false"}, args...)...)
		cmd.Dir = root
		if out, err := cmd.CombinedOutput(); err != nil {
			t.Fatalf("git %v: %v: %s", args, err, out)
		}
	}
	run("init", "-q")
	if err := os.WriteFile(filepath.Join(root, "a.txt"), []byte("1\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	run("add", ".")
	run("commit", "-qm", "base")
	run("branch", "base")
	if err := os.WriteFile(filepath.Join(root, "b.txt"), []byte("2\n"), 0o644); err != nil {
		t.Fatal(err)
	}
	run("add", ".")
	run("commit", "-qm", "head")

	var diag bytes.Buffer
	files, statuses, err := detectChanges(newChangeSource(newHostGit(root), root, &diag), root, "base")
	if err != nil || strings.Join(files, ",") != "b.txt" || statuses["b.txt"] != 'A' {
		t.Fatalf("answer = %v %v %v", files, statuses, err)
	}
	files, statuses, err = detectChanges(newChangeSource(newHostGit(root), root, &diag), root, "no-such-base")
	if files != nil || statuses != nil || err == nil || !strings.Contains(err.Error(), `"no-such-base"`) {
		t.Fatalf("unknown base = %v %v %v", files, statuses, err)
	}
	if !strings.Contains(diag.String(), "no-such-base") {
		t.Fatalf("git's complaint did not reach the diagnostics writer: %q", diag.String())
	}
}
