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
// Nothing here can make detection say less. Every way it can go wrong
// (no git on PATH, a git inside the repository, a repository root the
// adapter refuses, a timeout) leaves gitdiff with no answer, and the run
// falls back to building more, exactly as a failed git diff always did.

import (
	"context"
	"io"
	"os/exec"
	"path/filepath"
	"strings"
	"time"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	gitadapter "github.com/adhithyan15/coding-adventures/code/packages/go/source-control-git"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitdiff"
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

// newChangeSource assembles change detection's source for the repository
// at repoRoot (absolute and clean, as main computes it). Git's own
// complaints, when it fails, go to diagnostics.
//
// When no trustworthy git can be found, the Source has no Provider: gitdiff
// then reports "no provider", and the caller falls back.
func newChangeSource(repoRoot string, diagnostics io.Writer) gitdiff.Source {
	program, ok := resolveGit(repoRoot)
	if !ok {
		return gitdiff.Source{Recorder: sc.Discard{}}
	}
	return gitdiff.Source{
		Provider: gitadapter.Git{
			Program:  program,
			RepoRoot: repoRoot,
			Runner:   gitrunner.Runner{Diagnostics: diagnostics},
			Limits:   sc.DefaultLimits(),
		},
		Recorder: sc.Discard{},
	}
}

// resolveGit finds git once, as an absolute path, and refuses a git that
// lives inside the repository being built: a checked-in or planted "git"
// would otherwise answer the question about its own repository (issue
// #21855, "Windows program lookup").
//
//	PATH has /usr/bin/git, repo is /work/repo    → /usr/bin/git, true
//	PATH has /work/repo/tools/git                 → "", false
//	no git on PATH                                → "", false
//
// exec.LookPath already refuses a match found through a relative PATH
// entry such as "." (exec.ErrDot), so a git in the current directory is
// never picked up by accident.
func resolveGit(repoRoot string) (string, bool) {
	found, err := lookPath(gitProgram)
	if err != nil {
		return "", false
	}
	program, err := filepath.Abs(found)
	if err != nil || insideDir(program, repoRoot) {
		return "", false
	}
	return program, true
}

// insideDir reports whether path is dir or lies under it. Both are
// absolute and clean. File names on Windows and macOS usually compare
// without case, so this compares without case everywhere: refusing a git
// that merely looks inside is the safe mistake.
//
//	/work/repo/tools/git   /work/repo   true
//	/work/Repo/git         /work/repo   true  (case ignored)
//	/work/repo2/git        /work/repo   false (a sibling, not a child)
//	/usr/bin/git           /work/repo   false
func insideDir(path, dir string) bool {
	p, d := strings.ToLower(path), strings.ToLower(dir)
	sep := string(filepath.Separator)
	return p == d || strings.HasPrefix(p, strings.TrimSuffix(d, sep)+sep)
}

// detectChanges asks gitdiff for the change list against diffBase, within
// changeDetectionTimeout.
func detectChanges(src gitdiff.Source, repoRoot, diffBase string) ([]string, gitdiff.ChangeStatuses, error) {
	ctx, cancel := context.WithTimeout(context.Background(), changeDetectionTimeout)
	defer cancel()
	return gitdiff.GetChangedFilesWithStatus(ctx, src, repoRoot, diffBase)
}
