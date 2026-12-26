// Package gitdiff provides change detection for the build tool.
//
// Instead of maintaining a cache file, the build tool asks which files
// changed between the current branch (HEAD) and a base revision (typically
// origin/main). Changed files are mapped to packages, then the dependency
// graph's AffectedNodes() finds everything that needs rebuilding.
//
// This is the DEFAULT change detection mode. Version control is the source
// of truth.
//
// # Where the answer comes from (KILN19, issue #21781)
//
// The question "which paths changed?" goes through the source-control port
// (go/source-control), never to git directly:
//
//	main (the composer)
//	  │ picks the git adapter and its process Runner, and passes them in
//	  ▼
//	Source{Provider, Recorder}
//	  │
//	  ▼
//	GetChangedFilesWithStatus ──▶ sourcecontrol.ChangesOrEverything
//	                                 │
//	                                 ▼
//	                              Provider.Changes (git, a change list,
//	                              or a simulated provider in tests)
//
// This package imports the port only. It never names an adapter and never
// starts the process that answers, so the same code works against any
// store a composer can wire in, and tests can script the answer. The
// hardening that keeps a repository's own configuration from running
// programs lives in the git adapter (KILN19 §6.1).
//
// Two follow-up passes still talk to git through internal/gitexec, because
// the port has no neutral question for them yet: the BUILD-front marker
// pass below (git's -G line search) and the CI workflow patch
// (ci_workflow.go). Both only ever add work, and both fail closed. Neither
// looks git up or reads the build tool's environment: they run the
// gitexec.Git the composer passes in (Source.Git here, an argument for the
// CI patch), the same absolute program as the port's adapter with the same
// environment built from nothing (issue #22197).
package gitdiff

import (
	"bytes"
	"context"
	"path/filepath"
	"strings"

	sc "github.com/adhithyan15/coding-adventures/code/packages/go/source-control"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/gitexec"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/globmatch"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/pkgmeta"
)

func isBuildFront(base string) bool {
	return pkgmeta.IsBuildFront(base)
}

// StatusOrdinary is a pseudo-status the host records for a path that must be
// treated as an ordinary change whatever Git says (for example a BUILD front
// whose diff adds or removes a platform-unsupported marker line).
const StatusOrdinary byte = '!'

// StatusLocalFront is a pseudo-status the host records for a root BUILD front
// that Git reports as modified in place AND that the host's veto pass
// positively examined and cleared (see WithClearedFronts). ClassifyChangedFiles
// treats a BUILD front as package-local only with this status, so a front the
// host never examined (it could not map the path to a package, or the veto
// pass was skipped) is ordinary: the rule fails closed.
const StatusLocalFront byte = 'L'

// ChangeStatuses maps a changed path to one status byte. Change detection
// records the port's three neutral kinds:
//
//	port kind                 status
//	sourcecontrol.Added       A
//	sourcecontrol.Modified    M
//	sourcecontrol.Deleted     D
//
// The host may then overwrite a status with StatusOrdinary (a veto) or
// StatusLocalFront (a cleared BUILD front). Callers that build a map by hand
// may use other bytes (tests use git's T, for example); every byte but A and
// M is non-additive.
//
// The port has no "type changed" kind: a git T (a file that became a
// symlink, say) arrives as Modified, as any of the port's adapters would
// report it (KILN19 §2). The build tool's host restores the conservative
// answer from the checked-out tree (main's change_kinds.go).
//
// Only an addition or an in-place modification can leave a package-local
// metadata change local (see ClassifyChangedFiles). A nil map means "status
// unknown", which makes every metadata path propagate: callers that cannot
// say how a file changed get the conservative behaviour.
type ChangeStatuses map[string]byte

// Additive reports whether path was added or modified in place. Anything
// else, including a path with no recorded status, is not additive.
func (statuses ChangeStatuses) Additive(path string) bool {
	status, ok := statuses[path]
	return ok && (status == 'A' || status == 'M')
}

// Modified reports whether path was modified in place (status exactly M).
func (statuses ChangeStatuses) Modified(path string) bool {
	status, ok := statuses[path]
	return ok && status == 'M'
}

// WithOrdinary returns a copy of statuses in which every path in paths is
// StatusOrdinary. A nil map stays nil (unknown stays unknown) and an empty
// paths set returns statuses itself.
func (statuses ChangeStatuses) WithOrdinary(paths map[string]bool) ChangeStatuses {
	if statuses == nil || len(paths) == 0 {
		return statuses
	}
	copied := make(ChangeStatuses, len(statuses))
	for path, status := range statuses {
		copied[path] = status
	}
	for path := range paths {
		if _, ok := copied[path]; ok {
			copied[path] = StatusOrdinary
		}
	}
	return copied
}

// WithClearedFronts returns a copy of statuses in which every path in paths
// whose status is exactly M becomes StatusLocalFront. Any other path, and any
// path in paths that has no status, is left alone. A nil map stays nil and an
// empty paths set returns statuses itself.
func (statuses ChangeStatuses) WithClearedFronts(paths map[string]bool) ChangeStatuses {
	if statuses == nil || len(paths) == 0 {
		return statuses
	}
	copied := make(ChangeStatuses, len(statuses))
	for path, status := range statuses {
		copied[path] = status
	}
	for path := range paths {
		if copied[path] == 'M' {
			copied[path] = StatusLocalFront
		}
	}
	return copied
}

// Source is what change detection needs from the host. The composer (the
// build tool's main) fills it in; nothing here picks a backend.
type Source struct {
	// Provider answers "what changed?" (the source-control port). Nil is
	// allowed: it means there is no answer, so detection fails and the
	// caller falls back to building more.
	Provider sc.ChangeProvider
	// Recorder receives the port's one structured Event per question. Nil
	// records nothing.
	Recorder sc.Recorder
	// Git is the program and environment for the BUILD-front marker pass,
	// the one question here the port cannot ask yet. The composer builds
	// it (gitexec.Git{Program, Env}). The zero value makes that pass fail,
	// which marks every changed BUILD front ordinary: more work, never less.
	Git gitexec.Git
}

// headRevision is the "to" side of every question: the commit checked out.
const headRevision = "HEAD"

// GetChangedFiles returns the paths changed on HEAD since the point it
// shares with diffBase, relative to the repository root with "/"
// separators.
//
// The two outcomes a caller must never confuse are kept apart:
//
//	version control answered, nothing changed   non-nil empty slice, nil error
//	it gave no usable answer                    nil slice, non-nil error
//
// See GetChangedFilesWithStatus for why that distinction matters.
func GetChangedFiles(ctx context.Context, src Source, repoRoot, diffBase string) ([]string, error) {
	files, _, err := GetChangedFilesWithStatus(ctx, src, repoRoot, diffBase)
	return files, err
}

// GetChangedFilesWithStatus is GetChangedFiles plus each path's status.
//
// The port reports a rename as the deletion of its old path (D) and the
// addition of its new path (A), so a rename out of, into or within a
// metadata location always carries a D and therefore propagates.
//
// The point HEAD shares with diffBase is their merge base: changes that
// landed on the base after this branch left it are not this branch's
// changes. When the two share no history at all (an orphan base), the port
// compares HEAD with diffBase itself (KILN19 §3).
//
// It has three outcomes, and the error is the ONLY way to tell the first two
// apart from each other:
//
//	Outcome                      | files          | statuses         | err
//	-----------------------------|----------------|------------------|-----------
//	paths changed                | the paths      | one per path     | nil
//	empty diff (tree == base)    | []string{}     | ChangeStatuses{} | nil
//	no usable answer             | nil            | nil              | *DiffError
//
// An empty diff is a real answer: "this branch changes nothing relative to
// its base", so nothing needs building. That happens, for example, when a pull
// request's change lands on main through another pull request first, and the
// branch is then merged up to main. No usable answer (version control failed,
// timed out or answered with something the port refuses, a shallow
// repository, or no provider at all) is no answer, and the caller falls back
// to something conservative (hashing in run(), a full plan in -emit-plan).
//
// These used to share one return value (nil, nil). The caller tested
// len(files) > 0, so every empty diff took the failure fallback, and on a
// fresh CI runner, where the hash cache is empty, that fallback rebuilds and
// re-tests every package in the repository: hours of CI for a pull request
// that changed nothing.
//
// ctx bounds every process started on the way, including the BUILD-front
// marker pass.
func GetChangedFilesWithStatus(ctx context.Context, src Source, repoRoot, diffBase string) ([]string, ChangeStatuses, error) {
	from, err := sc.NewRevision(diffBase)
	if err != nil {
		return nil, nil, &DiffError{Base: diffBase, Outcome: sc.InvalidQuery, Err: err}
	}
	to, err := sc.NewRevision(headRevision)
	if err != nil {
		return nil, nil, &DiffError{Base: diffBase, Outcome: sc.InvalidQuery, Err: err}
	}
	rec := &lastEvent{next: src.Recorder}
	set, outcome := sc.ChangesOrEverything(ctx, src.Provider, sc.Query{From: from, To: to}, sc.DefaultLimits(), rec)
	if outcome != sc.Answered || set.IsEverything() {
		return nil, nil, &DiffError{Base: diffBase, Outcome: outcome, Problem: rec.event.Problem, Err: rec.event.ProviderError}
	}
	files, statuses := fromChangeSet(set)
	return files, withMarkerTouchedFronts(ctx, src.Git, repoRoot, diffBase, files, statuses), nil
}

// fromChangeSet turns the port's canonical answer into the paths and
// statuses the classifier reads. Both are non-nil, even when empty, so
// callers that test for nil ("was there an answer?") and callers that test
// for length ("did anything change?") agree.
//
//	{added a.go, deleted b/old.md}  →  [a.go b/old.md], {a.go: A, b/old.md: D}
func fromChangeSet(set sc.ChangeSet) ([]string, ChangeStatuses) {
	changes := set.Changes()
	files := make([]string, 0, len(changes))
	statuses := make(ChangeStatuses, len(changes))
	for _, change := range changes {
		files = append(files, change.Path)
		statuses[change.Path] = kindStatus(change.Kind)
	}
	return files, statuses
}

// kindStatus maps a port kind to its status byte. NewChangeSet admits only
// the three kinds, so the last line is unreachable; if it were reached, the
// path would be read as an ordinary, propagating change.
func kindStatus(kind sc.Kind) byte {
	switch kind {
	case sc.Added:
		return 'A'
	case sc.Modified:
		return 'M'
	case sc.Deleted:
		return 'D'
	}
	return StatusOrdinary
}

// lastEvent keeps the port's event for DiffError, and passes it on to the
// composer's Recorder.
type lastEvent struct {
	next  sc.Recorder
	event sc.Event
}

func (r *lastEvent) Record(event sc.Event) {
	r.event = event
	if r.next != nil {
		r.next.Record(event)
	}
}

// DiffError says change detection gave no usable answer. Branch on Outcome,
// and on Err with errors.Is, never on the text, which is for logs.
type DiffError struct {
	Base    string     // the base revision, as the caller gave it
	Outcome sc.Outcome // why the port fell back
	Problem sc.Problem // the port's own refusal, if it made one
	Err     error      // the provider's (or the revision's) error, if any
}

// Error renders the failure in English, from the messages catalog. It
// names the base, which came from the build tool's own command line, so a
// log says which comparison failed. The provider's error text is its own
// (an adapter's catalog sentence); git's own complaint, when there is one,
// reaches the log through the composer's Runner instead.
func (e *DiffError) Error() string {
	m := English()
	text := m.DiffFailed + quoted(e.Base) + m.Separator + sc.English().Outcome(e.Outcome)
	if e.Problem != sc.ProblemNone {
		text += m.Separator + e.Problem.Error()
	}
	if e.Err != nil {
		text += m.Separator + e.Err.Error()
	}
	return text
}

// Unwrap exposes the provider's error to errors.Is and errors.As.
func (e *DiffError) Unwrap() error { return e.Err }

// buildFrontPathspecs select every BUILD front at any depth.
var buildFrontPathspecs = []string{
	":(glob)**/BUILD", ":(glob)**/BUILD_linux", ":(glob)**/BUILD_mac",
	":(glob)**/BUILD_mac_and_linux", ":(glob)**/BUILD_windows",
}

// withMarkerTouchedFronts marks StatusOrdinary every changed BUILD front
// whose diff adds or removes a line containing the platform-unsupported
// marker (pkgmeta.UnsupportedMarker). Marking or un-marking a package changes
// whether its dependents run at all, so such an edit is never package-local.
// It costs one extra `git diff -G` call, and only when a BUILD front changed.
//
// The port has no neutral "which changed lines match?" question, so this
// pass still asks git, through internal/gitexec's hardened door with the
// program and environment the composer resolved (git), and only about the
// merge-base range, base...HEAD. If that fails for any reason,
// every changed BUILD front is marked ordinary: the pass can only ever add
// work.
//
// It deliberately does not retry the two tips. The port may have answered
// base...HEAD while this separate git call failed; comparing the tips
// instead would miss a marker the branch removed when the base's own later
// commits removed it too, and keep that front package-local. Proving that
// the histories are really unrelated takes the adapter's two checks (KILN19
// §6.1); repeating them here is not worth it for a case where marking every
// front ordinary is cheap and always safe.
func withMarkerTouchedFronts(ctx context.Context, git gitexec.Git, repoRoot, diffBase string, files []string, statuses ChangeStatuses) ChangeStatuses {
	if statuses == nil {
		return nil
	}
	var fronts []string
	for _, file := range files {
		if isBuildFront(file[strings.LastIndex(file, "/")+1:]) {
			fronts = append(fronts, file)
		}
	}
	if len(fronts) == 0 {
		return statuses
	}
	run := func(revisionRange string) ([]byte, error) {
		args := []string{"--no-renames", "--name-only", "-z", "-G", pkgmeta.UnsupportedMarker, revisionRange, "--"}
		args = append(args, buildFrontPathspecs...)
		return git.CommandContext(ctx, repoRoot, "diff", args...).Output()
	}
	out, err := run(diffBase + "..." + headRevision)
	marked := map[string]bool{}
	if err != nil {
		for _, front := range fronts {
			marked[front] = true
		}
	} else {
		for _, path := range bytes.Split(out, []byte{0}) {
			if len(path) > 0 {
				marked[string(path)] = true
			}
		}
	}
	return statuses.WithOrdinary(marked)
}

// MapFilesToPackages maps changed file paths to package names: every package
// whose own BUILD must re-run. It is the union of the two sets
// ClassifyChangedFiles returns; callers that propagate changes to dependents
// must use ClassifyChangedFiles instead.
func MapFilesToPackages(changedFiles []string, packages []discovery.Package, repoRoot string) map[string]bool {
	propagating, local := ClassifyChangedFiles(changedFiles, packages, repoRoot, nil)
	for name := range local {
		propagating[name] = true
	}
	return propagating
}

// ClassifyChangedFiles maps changed file paths to packages and splits them by
// whether the change can reach the package's dependents.
//
// For shell BUILD packages (or Starlark packages without declared srcs),
// a file belongs to a package if its path starts with the package's
// directory path, and any file change triggers a rebuild of that package.
// Whether the change also rebuilds the package's dependents depends on the
// file:
//
//	Package type      | File changed (status)          | Package | Dependents
//	------------------|--------------------------------|---------|-----------
//	Shell BUILD       | src/main.py                    | YES     | YES
//	Shell BUILD       | README.md                      | YES     | YES (read by packaging)
//	Shell BUILD       | CHANGELOG.md (A or M)          | YES     | NO  (local)
//	Shell BUILD       | CHANGELOG.d/x.md (A or M)      | YES     | NO  (local)
//	Shell BUILD       | required_capabilities.json (M) | YES     | NO  (local)
//	Shell BUILD       | CHANGELOG.md (D, T, R)         | YES     | YES (may be required)
//	Shell BUILD       | evidence/run.sh                | YES     | YES (not a data type)
//	Shell BUILD       | sub/required_capabilities.json | YES     | YES (nested)
//	Starlark, srcs    | CHANGELOG.md (not in srcs)     | NO      | NO
//	Starlark, srcs    | CHANGELOG.md (in srcs)         | YES     | YES
//	Starlark, srcs    | src/main.py                    | YES     | YES
//	Starlark, srcs    | BUILD                          | YES     | YES
//	Rust shell        | BUILD, BUILD_<os> (M)          | YES     | NO  (local)
//	Rust shell        | BUILD (A, D, T, or !)          | YES     | YES (selection may change)
//	Rust shell        | BUILD (M) + src/lib.rs         | YES     | YES
//	non-Rust shell    | BUILD (M)                      | YES     | YES (dependents use its output)
//	Starlark, no srcs | BUILD (M)                      | YES     | YES
//	Shell BUILD       | nested/BUILD, BUILD.bak        | YES     | YES (not a front)
//
// The "local" rows are package-local metadata (internal/pkgmeta): files no
// dependent's build or tests can read, added or modified in place according
// to statuses. A nil statuses map classifies nothing as local. Such a
// package is returned in local, and only there; a package that also has an
// ordinary change is propagating.
//
// For Starlark BUILD packages with declared srcs, we apply strict filtering:
// only trigger a rebuild if the changed file matches one of the declared
// source patterns (or is a BUILD file itself). This means editing README.md
// or CHANGELOG.md in a Starlark package does NOT trigger a rebuild. A
// declared source is an input the package author named, so it always
// propagates, even when its name looks like metadata.
func ClassifyChangedFiles(changedFiles []string, packages []discovery.Package, repoRoot string, statuses ChangeStatuses) (propagating, local map[string]bool) {
	propagating = make(map[string]bool)
	local = make(map[string]bool)

	// Build relative path lookup with Starlark metadata.
	type pkgInfo struct {
		name         string
		relPath      string // repo-root-relative, platform separators
		language     string
		isStarlark   bool
		declaredSrcs []string
	}
	var pkgPaths []pkgInfo

	for _, pkg := range packages {
		rel, err := filepath.Rel(repoRoot, pkg.Path)
		if err != nil {
			continue
		}
		pkgPaths = append(pkgPaths, pkgInfo{
			name:         pkg.Name,
			relPath:      filepath.ToSlash(rel),
			language:     pkg.Language,
			isStarlark:   pkg.IsStarlark,
			declaredSrcs: pkg.DeclaredSrcs,
		})
	}

	for _, raw := range changedFiles {
		// Normalize to forward slashes for consistent matching. On Linux and
		// macOS a backslash is an ordinary filename byte and survives, which
		// keeps such a path out of the metadata list (conservative).
		f := filepath.ToSlash(raw)

		for _, pkg := range pkgPaths {
			if !strings.HasPrefix(f, pkg.relPath+"/") && f != pkg.relPath {
				continue
			}

			// File is under this package's directory.
			relToPackage := strings.TrimPrefix(f, pkg.relPath+"/")
			if f == pkg.relPath {
				relToPackage = ""
			}

			if !pkg.isStarlark || len(pkg.declaredSrcs) == 0 {
				// Shell BUILD or no declared srcs: any file triggers a
				// rebuild; only package-local files stop there.
				// Only an addition or in-place edit of metadata can be
				// local. A deleted, renamed-away or retyped metadata file
				// can break a dependent that needs it to exist (packaging
				// file lists).
				//
				// A root BUILD front is local only when it was modified in place
				// (an added or deleted front changes which file a platform
				// selects), the package is a shell package of a language in
				// the closed gate, AND the host's veto pass cleared it
				// (StatusLocalFront). A plain M is not enough: fail closed.
				switch {
				case pkgmeta.IsBuildFront(relToPackage):
					if statuses[raw] == StatusLocalFront && !pkg.isStarlark && pkgmeta.BuildFrontLocalFor(pkg.language) {
						local[pkg.name] = true
					} else {
						propagating[pkg.name] = true
					}
				case pkgmeta.IsMetadata(relToPackage) && statuses.Additive(raw):
					local[pkg.name] = true
				default:
					propagating[pkg.name] = true
				}
				break
			}

			// Starlark package with declared srcs: strict filtering.
			// BUILD file changes always trigger a rebuild — the build
			// definition itself changed.
			base := filepath.Base(relToPackage)
			if isBuildFront(base) {
				propagating[pkg.name] = true
				break
			}

			// Check if the file matches any declared source pattern.
			for _, pattern := range pkg.declaredSrcs {
				if globmatch.MatchPath(pattern, relToPackage) {
					propagating[pkg.name] = true
					break
				}
			}
			break // file matched to this package, don't check others
		}
	}

	// A package with any propagating change is not local-only.
	for name := range propagating {
		delete(local, name)
	}
	return propagating, local
}
