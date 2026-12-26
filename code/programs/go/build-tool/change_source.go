package main

// Change detection's source: where the composer wires the port
// ============================================================
//
// internal/gitdiff asks the source-control port (go/source-control) "which
// paths changed?" and knows nothing about who answers. This file is the one
// place that decides: it picks the git adapter (go/source-control-git),
// gives it an absolute git and a Runner with process authority
// (internal/gitrunner), and hands gitdiff only the port's interface
// (CLAUDE.md principles 16-18, KILN19 §2: adapters are imported only by
// the composer).
//
//	main ─ newChangeSource ─▶ gitdiff.Source{Provider: gitadapter.Git{…}}
//	                                              │
//	                                              └─ Runner: gitrunner.Runner
//
// It is also where the run's one git is resolved (newHostGit): the absolute
// program, checked against the repository by place rather than by
// spelling, and the environment built from nothing. The port's adapter and
// the passes that still run git through internal/gitexec all get that same
// git, so none of them searches PATH again or inherits the build tool's
// environment (issue #22197).
//
// Nothing here can make detection say less. Every way it can go wrong
// (no git on PATH, a git inside the repository, a repository root the
// adapter refuses, a timeout) leaves gitdiff with no answer, and the run
// falls back to building more, exactly as a failed git diff always did.

import (
	"context"
	"io"
	"os"
	"os/exec"
	"path/filepath"
	"slices"
	"strings"
	"time"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitdiff"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitexec"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitrunner"
)

// changeDetectionTimeout bounds one change-detection question, every git
// process included. A repository's configuration can include a FIFO that
// blocks git forever; past this, detection has no answer and the run
// builds more. A real diff of this repository takes seconds.
var changeDetectionTimeout = 5 * time.Minute

// gitProgram is git's name on PATH.
const gitProgram = "git"

// lookPath finds a program on PATH. A variable so tests can stand in a
// lookup that fails or that resolves inside the repository.
var lookPath = exec.LookPath

// newHostGit resolves the build tool's one git for the repository at
// repoRoot (absolute and clean, as main computes it): the program
// resolveGit accepts, and the environment the source-control adapter
// builds from nothing (gitadapter.Environment, KILN19 §6.1). Every git
// question of the run uses it: the port's adapter for the change list, and
// gitexec for the passes the port cannot ask yet (the BUILD-front -G pass,
// the CI-workflow patch and the ls-files validators; issue #22197).
//
//	main ─ newHostGit ─▶ gitexec.Git{Program, Env}
//	                        ├─▶ newChangeSource ─▶ gitadapter.Git{Program, …}
//	                        │                      and gitdiff.Source.Git (-G)
//	                        ├─▶ gitdiff.AnalyzeCIWorkflowChanges (ci.yml patch)
//	                        └─▶ validator.Validate… (ls-files)
//
// When no trustworthy git can be found, or the root is one the adapter
// refuses, it returns the zero Git, which every pass treats as a failed
// git: detection falls back, the -G pass marks every front ordinary, the
// ci.yml patch selects every toolchain, and a validator fails.
func newHostGit(repoRoot string) gitexec.Git {
	program, ok := resolveGit(repoRoot)
	if !ok {
		return gitexec.Git{}
	}
	env, err := gitadapter.Environment(repoRoot)
	if err != nil {
		return gitexec.Git{}
	}
	return gitexec.Git{Program: program, Env: env}
}

// newChangeSource assembles change detection's source for the repository
// at repoRoot (absolute and clean, as main computes it) from the run's git
// (newHostGit). Git's own complaints, when it fails, go to diagnostics.
//
// When there is no git (the zero Git), the Source has no Provider: gitdiff
// then reports "no provider", and the caller falls back.
func newChangeSource(git gitexec.Git, repoRoot string, diagnostics io.Writer) gitdiff.Source {
	if git.Program == "" {
		return gitdiff.Source{Recorder: sc.Discard{}}
	}
	return gitdiff.Source{
		Provider: gitadapter.Git{
			Program:  git.Program,
			RepoRoot: repoRoot,
			Runner:   gitrunner.Runner{Diagnostics: diagnostics},
			Limits:   sc.DefaultLimits(),
		},
		Recorder: sc.Discard{},
		Git:      git,
	}
}

// resolveGit finds git once and refuses a git that lives inside the
// repository being built: a checked-in or planted "git" would otherwise
// answer the question about its own repository (issue #21855, "Windows
// program lookup"). It returns the program with every symlink resolved,
// so what runs is the very file that was checked (issue #22197).
//
//	PATH has /usr/bin/git, repo is /work/repo     → /usr/bin/git, true
//	PATH has /work/repo/tools/git                  → "", false
//	PATH has /bin/git → /work/repo/tools/git       → "", false (a symlinked git)
//	PATH has /work/link/git, /work/link → /work/repo
//	                                               → "", false (a symlinked parent)
//	repo is /work/link, /work/link → /work/repo, PATH has /work/repo/git
//	                                               → "", false (a symlinked root)
//	git or the root cannot be resolved             → "", false (fail closed)
//	no git on PATH                                 → "", false
//
// exec.LookPath already refuses a match found through a relative PATH
// entry such as "." (exec.ErrDot), so a git in the current directory is
// never picked up by accident.
//
// # Comparing places, not spellings
//
// A path string is only one spelling of a place. Symlinks, Windows
// junctions and 8.3 short names (C:\PROGRA~1), letter case, Unicode
// normalisation, bind mounts and Windows subst drives all give one
// directory several spellings, and the old check compared spellings. So
// the check now works in four layers, and refuses if any one says
// "inside". "The repository" is every enclosing work tree of repoRoot, not
// the root alone (repositoriesAbove): a submodule, a nested worktree or a
// --root subdirectory leaves no part of the outer checkout trusted.
//
//  1. Spellings, case ignored (insideDir): the program as found and as
//     resolved, against the root as given and as resolved. Cheap, and it
//     refuses a git found through the repository even when the file it
//     reaches lies outside.
//  2. Resolved paths: filepath.EvalSymlinks follows every symlink in the
//     program and in the root. (Since Go 1.23 it leaves Windows junctions
//     in place; layers 3 and 4 still see through them.) On Windows it also
//     expands 8.3 short names and corrects letter case, so
//     C:\WORK\REPO~1 and c:\work\repository compare equal.
//  3. Identity (sharesDirWith): the program's resolved path and each
//     directory above it are stat'ed and compared with the root by
//     os.SameFile (device and inode; volume serial and file index on
//     Windows). This sees through what no path string shows: a
//     case-insensitive filesystem (macOS, Windows), a different Unicode
//     normalisation of the same name, a bind mount, a subst drive.
//  4. The walk (walksOutside): the found path is resolved as the kernel
//     resolves it, one name and one symlink hop at a time, and every
//     directory a name is read from must pass layers 1 and 3. A chain that
//     passes through the repository part-way, or a PATH directory under an
//     alias that the repository turns into a symlink out, ends outside but
//     was chosen by the repository, and is refused. A Windows junction,
//     which the walk cannot follow hop by hop, refuses.
//
// Every step that cannot answer (an unresolvable path, a failed stat)
// refuses: no trustworthy git means no provider, and the run builds more.
//
// What it cannot see, and why that is acceptable:
//
//   - A hard link to a file in the repository, placed outside it. Finding
//     one means searching the repository for the program's inode. Planting
//     it needs write access outside the checkout, which is outside this
//     check's threat (a build step that can write the checkout).
//   - A directory on the resolved path replaced by a symlink after this
//     check and before git starts. That too needs write access to a
//     directory outside the checkout.
func resolveGit(repoRoot string) (string, bool) {
	found, err := lookPath(gitProgram)
	if err != nil {
		return "", false
	}
	spelled, err := filepath.Abs(found)
	if err != nil {
		return "", false
	}
	program, err := filepath.EvalSymlinks(spelled)
	if err != nil {
		return "", false
	}
	root, err := filepath.EvalSymlinks(repoRoot)
	if err != nil {
		return "", false
	}
	// EvalSymlinks keeps an absolute path absolute; Abs is belt and braces
	// for the adapter, which refuses a relative program.
	if program, err = filepath.Abs(program); err != nil {
		return "", false
	}
	if root, err = filepath.Abs(root); err != nil {
		return "", false
	}
	// The root as given, made absolute, so a relative root still compares.
	givenRoot, err := filepath.Abs(repoRoot)
	if err != nil {
		return "", false
	}
	// Where the found file lives, its directory's symlinks resolved: a PATH
	// entry that reaches the checkout through an alias outside it, its git a
	// symlink out again, is still a file in the checkout.
	home, err := filepath.EvalSymlinks(filepath.Dir(spelled))
	if err != nil {
		return "", false
	}
	if home, err = filepath.Abs(home); err != nil {
		return "", false
	}
	// Every enclosing work tree, found from the resolved root (compared by
	// spelling and identity) and from the root as given (spelling only: a
	// PATH entry written through the same alias is inside).
	trees := repositoriesAbove(root)
	spellings := append(repositoriesAbove(givenRoot), trees...)
	spelledInside := func(path string) bool {
		return slices.ContainsFunc(spellings, func(dir string) bool { return insideDir(path, dir) })
	}
	sameAsInside := func(path string) (bool, error) {
		for _, tree := range trees {
			if inside, err := sharesDirWith(path, tree); err != nil || inside {
				return inside, err
			}
		}
		return false, nil
	}
	if !endsOutside(spelled, program, home, spelledInside, sameAsInside) {
		return "", false
	}
	// Layer 4: every directory the lookup reads a name from, one symlink
	// hop at a time. A chain may pass through the repository part-way
	// (/opt/bin/git → /work/repo/tools/git → /tmp/x) and end outside it;
	// the repository then chose the program, so it is refused too.
	insideRoot := func(dir string) (bool, error) {
		if spelledInside(dir) {
			return true, nil
		}
		return sameAsInside(dir)
	}
	if !walksOutside(spelled, insideRoot) {
		return "", false
	}
	return program, true
}

// endsOutside is layers 1 to 3 on the three paths the lookup ends at: the
// file as found on PATH, the program it resolves to, and home, the found
// file's directory resolved.
//
//	spelledInside(found | program | home)     → false  (layers 1 and 2)
//	sameAsInside(program | home), or an error → false  (layer 3)
//	otherwise                                 → true
//
// The two questions are passed in so a test can make exactly one of them
// say "inside" for exactly one path. Against a real file system the walk
// (layer 4) asks them again at the file it reaches, so a test through
// resolveGit alone could not tell whether this check still ran.
func endsOutside(found, program, home string, spelledInside func(string) bool, sameAsInside func(string) (bool, error)) bool {
	if slices.ContainsFunc([]string{found, program, home}, spelledInside) {
		return false
	}
	for _, p := range []string{program, home} {
		if inside, err := sameAsInside(p); err != nil || inside {
			return false
		}
	}
	return true
}

// repositoriesAbove is every work tree holding start (absolute), innermost
// first: each directory with a .git entry (a directory, or the file a
// submodule or linked worktree has), or start alone when none has one. The
// repository being built can be nested (a submodule, a worktree inside
// another checkout, a --root subdirectory), and a build step there can
// write the outer checkout too. The same walk as the TypeScript tool's
// repositoriesAbove.
//
//	/work/outer/.git, /work/outer/sub/.git   (start /work/outer/sub)
//	  → [/work/outer/sub /work/outer]
//	/work/plain                              (no .git above it)
//	  → [/work/plain]
func repositoriesAbove(start string) []string {
	var found []string
	for dir := start; ; {
		// Stat follows symlinks, so a dangling .git link marks nothing.
		if _, err := os.Stat(filepath.Join(dir, ".git")); err == nil {
			found = append(found, dir)
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			break
		}
		dir = parent
	}
	if len(found) == 0 {
		return []string{start}
	}
	return found
}

// maxSymlinkHops bounds walksOutside, as the kernel bounds a lookup (Linux
// allows 40).
const maxSymlinkHops = 40

// walksOutside resolves an absolute path the way the kernel does, one
// component and one symlink hop at a time, and reports whether every
// directory a name is read from, and the file reached, lies outside the
// root by inside. A symlink is a name read from its directory, so a hop
// that passes through the repository is seen even when the chain ends
// outside it:
//
//	/x/link → /work/repo, PATH /x/link/out, /work/repo/out → /tmp
//	  reads "out" from /work/repo                      → false
//	/opt/bin/git → /work/repo/tools/git → /tmp/x
//	  reads "git" from /work/repo/tools                → false
//	/usr/bin/git (no links)                            → true
//
// Anything it cannot follow hop by hop refuses: a failed lstat or
// readlink, too many hops, a Windows reparse point that is not a symlink
// (Go reports junctions as irregular files), or a drive-relative target
// such as C:foo.
func walksOutside(path string, inside func(dir string) (bool, error)) bool {
	sep := string(filepath.Separator)
	volume := filepath.VolumeName(path)
	resolved := volume + sep
	pending := splitPath(path[len(volume):])
	hops := 0
	for len(pending) > 0 {
		name := pending[0]
		pending = pending[1:]
		switch name {
		case "", ".":
			continue
		case "..":
			// resolved holds no symlinks, so its parent is the real one.
			resolved = filepath.Dir(resolved)
			continue
		}
		if in, err := inside(resolved); err != nil || in {
			return false
		}
		next := filepath.Join(resolved, name)
		info, err := os.Lstat(next)
		if err != nil {
			return false
		}
		switch mode := info.Mode(); {
		case mode&os.ModeSymlink != 0:
			hops++
			if hops > maxSymlinkHops {
				return false
			}
			target, err := os.Readlink(next)
			if err != nil {
				return false
			}
			targetVolume := filepath.VolumeName(target)
			switch {
			case filepath.IsAbs(target):
				resolved = targetVolume + sep
				target = target[len(targetVolume):]
			case targetVolume != "":
				return false // C:foo: relative to a drive's current directory
			case strings.HasPrefix(target, sep) || strings.HasPrefix(target, "/"):
				resolved = filepath.VolumeName(resolved) + sep // \foo on Windows
			}
			pending = append(splitPath(target), pending...)
		case mode&os.ModeIrregular != 0:
			return false
		default:
			resolved = next
		}
	}
	in, err := inside(resolved)
	return err == nil && !in
}

// splitPath splits a path at either separator into its names.
func splitPath(path string) []string {
	return strings.FieldsFunc(path, func(r rune) bool { return r == '/' || r == filepath.Separator })
}

// insideDir reports whether path is dir or lies under it, comparing the
// spellings. Both are absolute and clean. File names on Windows and macOS
// usually compare without case, so this compares without case everywhere:
// refusing a git that merely looks inside is the safe mistake. It is a
// path-prefix check on whole components, never a bare string prefix.
//
//	/work/repo/tools/git   /work/repo   true
//	/work/Repo/git         /work/repo   true  (case ignored)
//	/work/repo2/git        /work/repo   false (a sibling, not a child)
//	/work/repo2            /work/repo   false
//	/usr/bin/git           /work/repo   false
func insideDir(path, dir string) bool {
	p, d := strings.ToLower(path), strings.ToLower(dir)
	sep := string(filepath.Separator)
	return p == d || strings.HasPrefix(p, strings.TrimSuffix(d, sep)+sep)
}

// sharesDirWith reports whether program, or any directory above it, is the
// same file-system object as root (see resolveGit, layer 3). An error from
// any stat is returned, and the caller refuses.
//
//	/usr/bin/git        /work/repo   stat /usr/bin/git, /usr/bin, /usr, /
//	                                 none is /work/repo → false
//	/Work/Repo/git      /work/repo   on a case-insensitive disk, /Work/Repo
//	                                 is /work/repo → true
func sharesDirWith(program, root string) (bool, error) {
	rootInfo, err := os.Stat(root)
	if err != nil {
		return false, err
	}
	for dir := program; ; {
		info, err := os.Stat(dir)
		if err != nil {
			return false, err
		}
		if os.SameFile(info, rootInfo) {
			return true, nil
		}
		parent := filepath.Dir(dir)
		if parent == dir {
			return false, nil
		}
		dir = parent
	}
}

// detectChanges asks gitdiff for the change list against diffBase, within
// changeDetectionTimeout.
func detectChanges(src gitdiff.Source, repoRoot, diffBase string) ([]string, gitdiff.ChangeStatuses, error) {
	ctx, cancel := context.WithTimeout(context.Background(), changeDetectionTimeout)
	defer cancel()
	return gitdiff.GetChangedFilesWithStatus(ctx, src, repoRoot, diffBase)
}
