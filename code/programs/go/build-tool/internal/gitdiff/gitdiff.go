// Package gitdiff provides git-based change detection for the build tool.
//
// Instead of maintaining a cache file, this module uses git diff to determine
// which files changed between the current branch and a base ref (typically
// origin/main). Changed files are mapped to packages, then the dependency
// graph's AffectedNodes() finds everything that needs rebuilding.
//
// This is the DEFAULT change detection mode. Git is the source of truth.
package gitdiff

import (
	"bytes"
	"errors"
	"fmt"
	"path/filepath"
	"strings"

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

// ChangeStatuses maps a raw changed Git path to the first letter of its
// `git diff --name-status` status: A (added), M (modified), D (deleted),
// T (type changed, e.g. a file became a symlink), R/C (renamed/copied, never
// produced with --no-renames, but parsed defensively), U, X or B.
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

// GetChangedFiles runs `git diff --no-renames --name-status -z <base>...HEAD` and returns
// the list of changed file paths relative to the repo root.
//
// Uses three-dot diff which shows changes since the merge base — exactly
// what we want for PR builds. Disabling rename detection includes both the
// deleted source and added destination, so consumers of either path rebuild.
// Falls back to two-dot diff if three-dot fails. The revisions are closed
// with "--" (spec 12, Change Detection), so a committed file named like a
// revision cannot make Git refuse to answer.
//
// The two outcomes a caller must never confuse are kept apart:
//
//	Git answered, nothing changed   non-nil empty slice, nil error
//	Git gave no usable answer       nil slice, non-nil error
//
// See GetChangedFilesWithStatus for why that distinction matters.
func GetChangedFiles(repoRoot, diffBase string) ([]string, error) {
	files, _, err := GetChangedFilesWithStatus(repoRoot, diffBase)
	return files, err
}

// GetChangedFilesWithStatus is GetChangedFiles plus each path's status.
//
// With --no-renames a rename is reported as the deletion of its old path (D)
// and the addition of its new path (A), so a rename out of, into or within a
// metadata location always carries a D and therefore propagates.
//
// It has three outcomes, and the error is the ONLY way to tell the first two
// apart from each other:
//
//	Outcome                      | files          | statuses         | err
//	-----------------------------|----------------|------------------|--------
//	paths changed                | the paths      | one per path     | nil
//	empty diff (tree == base)    | []string{}     | ChangeStatuses{} | nil
//	git failed / undecodable     | nil            | nil              | non-nil
//
// An empty diff is a real answer: "this branch changes nothing relative to
// its base", so nothing needs building. That happens, for example, when a pull
// request's change lands on main through another pull request first, and the
// branch is then merged up to main. A failure is no answer at all, and the
// caller falls back to something conservative (hashing in run(), a full plan
// in -emit-plan).
//
// These used to share one return value (nil, nil). The caller tested
// len(files) > 0, so every empty diff took the failure fallback, and on a
// fresh CI runner, where the hash cache is empty, that fallback rebuilds and
// re-tests every package in the repository: hours of CI for a pull request
// that changed nothing.
func GetChangedFilesWithStatus(repoRoot, diffBase string) ([]string, ChangeStatuses, error) {
	// Try three-dot diff first (merge base)
	out, threeDotErr := runGit(repoRoot, "diff", "--no-renames", "--name-status", "-z", diffBase+"...HEAD", "--")
	threeDot := true
	if threeDotErr != nil {
		// Fallback: two-dot diff. A shallow clone that lacks the merge base
		// can still compare the two tips directly.
		threeDot = false
		var twoDotErr error
		out, twoDotErr = runGit(repoRoot, "diff", "--no-renames", "--name-status", "-z", diffBase, "HEAD", "--")
		if twoDotErr != nil {
			return nil, nil, fmt.Errorf(
				"git diff against %q failed both ways: three-dot (%s...HEAD): %v; two-dot (%s HEAD): %v",
				diffBase, diffBase, threeDotErr, diffBase, twoDotErr)
		}
	}
	files, statuses, err := parseNameStatus(out)
	if err != nil {
		return nil, nil, fmt.Errorf("git diff against %q: %w", diffBase, err)
	}
	return files, withMarkerTouchedFronts(repoRoot, diffBase, threeDot, files, statuses), nil
}

// runGit runs git in dir and returns its standard output. On failure the
// error carries git's own standard error (trimmed and bounded), so a log says
// WHY the diff failed (unknown revision, not a repository, shallow clone)
// instead of only "exit status 128".
func runGit(dir string, args ...string) ([]byte, error) {
	cmd := gitexec.Command(dir, args[0], args[1:]...)
	var stderr bytes.Buffer
	cmd.Stderr = &stderr
	out, err := cmd.Output()
	if err != nil {
		detail := strings.TrimSpace(stderr.String())
		const maxDetail = 512
		if len(detail) > maxDetail {
			detail = detail[:maxDetail] + "..."
		}
		if detail != "" {
			return nil, fmt.Errorf("%w: %s", err, detail)
		}
		return nil, err
	}
	return out, nil
}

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
// If that call fails, every changed BUILD front is marked ordinary.
func withMarkerTouchedFronts(repoRoot, diffBase string, threeDot bool, files []string, statuses ChangeStatuses) ChangeStatuses {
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
	args := []string{"--no-renames", "--name-only", "-z", "-G", pkgmeta.UnsupportedMarker}
	if threeDot {
		args = append(args, diffBase+"...HEAD")
	} else {
		args = append(args, diffBase, "HEAD")
	}
	args = append(args, "--")
	args = append(args, buildFrontPathspecs...)
	out, err := gitexec.Command(repoRoot, "diff", args...).Output()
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

// parseNameStatus decodes `--name-status -z` output: a status token, then one
// path (two for R and C, which are both recorded as non-additive).
//
//	"M\x00a/x.go\x00D\x00b/CHANGELOG.md\x00" → [a/x.go b/CHANGELOG.md], {M, D}
//
// Empty output is an empty diff, which is a successful answer: a non-nil
// empty slice and a non-nil empty map, so callers that test for nil ("did Git
// answer?") and callers that test for length ("did anything change?") agree.
//
// Undecodable output (a truncated record, an empty path, or an empty field
// anywhere but the end) is an error, never
// the paths read so far: a partial list would silently drop the rest of the
// diff, and the packages it names would not be rebuilt.
func parseNameStatus(out []byte) ([]string, ChangeStatuses, error) {
	files := []string{}
	statuses := ChangeStatuses{}
	fields := bytes.Split(out, []byte{0})
	for index := 0; index < len(fields); {
		token := fields[index]
		index++
		if len(token) == 0 {
			// Every record ends in a NUL, so splitting leaves exactly one
			// empty field, at the very end. An empty field anywhere else
			// ("\x00\x00", a stray NUL between records) is not output Git
			// produces, and reading it as "nothing changed" would fail open.
			if index == len(fields) {
				break
			}
			return nil, nil, errUndecodableDiff
		}
		status := token[0]
		paths := 1
		if status == 'R' || status == 'C' {
			paths = 2
			status = 'R'
		}
		if index+paths > len(fields) {
			return nil, nil, errUndecodableDiff
		}
		for _, path := range fields[index : index+paths] {
			if len(path) == 0 {
				return nil, nil, errUndecodableDiff
			}
			files = append(files, string(path))
			// A path listed twice keeps its least additive status.
			if prior, seen := statuses[string(path)]; !seen || prior == 'A' || prior == 'M' {
				statuses[string(path)] = status
			}
		}
		index += paths
	}
	return files, statuses, nil
}

// errUndecodableDiff reports `--name-status -z` output that parseNameStatus
// could not decode completely.
var errUndecodableDiff = errors.New("undecodable `git diff --name-status -z` output (truncated record, empty path or stray NUL)")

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
