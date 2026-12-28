package adjpkg

// Where an ADJ manifest may live
// ==============================
//
// Discovery finds packages by walking down to BUILD files. It never enters a
// directory on its skip list, never looks below a BUILD file, and reads the
// words "packages" and "programs" as bucket boundaries. Each of those rules
// can make a directory that holds a manifest disappear:
//
//	code/packages/adj/facts/build/adj-package.json     skipped, never built
//	code/packages/adj/facts/programs/adj-package.json  read as another bucket
//	code/packages/adj/a/b/adj-package.json  (a/BUILD)  nested, never built
//	code/packages/adj/a/b/adj-package.json  (no BUILD) never built
//
// None of them is an error to the walk, so this second pass looks for the
// manifests themselves and demands that each one is the manifest of a package
// the tool will build as ADJ.

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"sort"
	"strconv"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// adjRoot is the only directory below which ADJ packages live.
const adjRoot = "code/packages/adj"

// UnbuildableCode is the stable diagnostic code of UnbuildableError.
const UnbuildableCode = "ADJ_PACKAGE_UNBUILDABLE"

// UnbuildableError lists every manifest the build tool would not build.
type UnbuildableError struct {
	Problems []string // "<repository path>: <reason>", sorted
}

func (e *UnbuildableError) Error() string {
	return UnbuildableCode + ": " + strings.Join(e.Problems, "; ")
}

// Lister returns the repository-relative, slash-separated paths of the files
// version control would carry (tracked, or new and not ignored) whose base
// name is ManifestName in any letter case. The caller supplies it, so this
// package starts no process of its own.
type Lister func() ([]string, error)

// CheckLocations returns an *UnbuildableError when any manifest under repoRoot
// is in a place the tool would never build it.
//
// Two sources are combined:
//
//   - code/packages/adj is walked in full, including skipped and ignored
//     directories. It holds only data, so the walk is cheap.
//   - the rest of the repository comes from list, so that dependency and
//     build output trees (node_modules, target) are neither walked nor
//     mistaken for source. When list is nil or fails there is no such view,
//     and the whole repository is walked instead: slower, but it can only
//     find more.
func CheckLocations(repoRoot string, list Lister) error {
	problems := make(map[string]string)
	manifests := make(map[string]bool)

	// A walk does not follow a root that is itself a symbolic link: it would
	// look at the link, find nothing and pass. Walk what the link names.
	repoRoot, err := filepath.EvalSymlinks(repoRoot)
	if err != nil {
		return errors.New("looking for " + ManifestName + ": " + err.Error())
	}

	if list != nil {
		listed, err := list()
		if err == nil {
			for _, name := range listed {
				// A path still in the index but gone from disk is a deletion.
				if _, err := os.Lstat(filepath.Join(repoRoot, filepath.FromSlash(name))); errors.Is(err, fs.ErrNotExist) {
					continue
				}
				manifests[name] = true
			}
		} else {
			list = nil
		}
	}
	// The ADJ tree is always walked from its own path, so that a linked code/
	// or code/packages/ above it is followed, as discovery follows code/.
	walkFrom := []string{adjRoot}
	if list == nil {
		walkFrom = append(walkFrom, ".")
	}
	for _, from := range walkFrom {
		if err := walk(repoRoot, from, manifests, problems); err != nil {
			return err
		}
	}

	for name := range manifests {
		if reason := unbuildable(repoRoot, name); reason != "" {
			problems[name] = reason
		}
	}
	if len(problems) == 0 {
		return nil
	}
	result := &UnbuildableError{}
	for name, reason := range problems {
		result.Problems = append(result.Problems, name+": "+reason)
	}
	sort.Strings(result.Problems)
	return result
}

// walk collects manifests below from. Inside the ADJ tree a symbolic link is
// itself a problem: discovery and hashing both pass over links in silence.
func walk(repoRoot, from string, manifests map[string]bool, problems map[string]string) error {
	start := filepath.Join(repoRoot, filepath.FromSlash(from))
	if _, err := os.Lstat(start); errors.Is(err, fs.ErrNotExist) {
		return nil
	}
	return filepath.WalkDir(start, func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			return errors.New("looking for " + ManifestName + ": " + err.Error())
		}
		relative, err := filepath.Rel(repoRoot, path)
		if err != nil {
			return err
		}
		name := filepath.ToSlash(relative)
		if entry.IsDir() {
			// Version control's own store, and tool worktrees that hold whole
			// second checkouts, are not part of this repository.
			if name == ".git" || name == ".claude" {
				return filepath.SkipDir
			}
			return nil
		}
		if entry.Type()&fs.ModeSymlink != 0 && (name == adjRoot || strings.HasPrefix(name, adjRoot+"/")) {
			problems[name] = "symbolic links are not followed, so what it points at is never built or hashed"
			return nil
		}
		if strings.EqualFold(entry.Name(), ManifestName) {
			manifests[name] = true
		}
		return nil
	})
}

func skipped(segment string) string {
	return "discovery skips " + strconv.Quote(segment) + " directories"
}

// unbuildable says why the manifest at the repository path name is not that of
// a package the tool builds, or returns "" when it is.
func unbuildable(repoRoot, name string) string {
	parts := strings.Split(name, "/")
	directories := parts[:len(parts)-1]
	if parts[len(parts)-1] != ManifestName {
		return "the manifest must be spelled " + ManifestName
	}
	// code/packages/adj, then at least one directory naming the package.
	if len(directories) < 4 || strings.Join(directories[:3], "/") != adjRoot {
		for _, segment := range directories {
			if discovery.IsSkippedDirectory(segment) {
				return skipped(segment)
			}
		}
		return "ADJ packages are built only below " + adjRoot
	}
	for _, segment := range directories[3:] {
		if discovery.IsSkippedDirectory(segment) {
			return skipped(segment)
		}
		if segment == "packages" || segment == "programs" {
			return strconv.Quote(segment) + " is read as a bucket boundary"
		}
	}
	// From code/ down to the parent: a BUILD there makes that directory the
	// package and hides everything below it.
	for depth := 1; depth < len(directories); depth++ {
		ancestor := strings.Join(directories[:depth], "/")
		if hasBuildFile(filepath.Join(repoRoot, filepath.FromSlash(ancestor))) {
			return "nested inside the package at " + ancestor
		}
	}
	// Discovery sees only the host's BUILD files, and CI plans on one host. A
	// package with only BUILD_windows would be planned by nobody there and
	// would vanish without a word. ADJ packages are data, with no reason to
	// be platform-specific, so every platform must see one.
	for _, goos := range []string{"linux", "darwin", "windows"} {
		directory := filepath.Join(repoRoot, filepath.FromSlash(strings.Join(directories, "/")))
		if discovery.GetBuildFileForPlatform(directory, goos) == "" {
			return "the directory has no BUILD file that " + goos + " would run"
		}
	}
	return ""
}

// hasBuildFile is true for a BUILD file of any platform: any of them makes the
// directory a package somewhere, and so hides what is below it.
func hasBuildFile(directory string) bool {
	for _, goos := range []string{"linux", "darwin", "windows"} {
		if discovery.GetBuildFileForPlatform(directory, goos) != "" {
			return true
		}
	}
	return false
}
