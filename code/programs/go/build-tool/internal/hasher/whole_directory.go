package hasher

// # Packages hashed whole
//
// A package is normally hashed through its language's row of the source-input
// registry: which suffixes and file names are source. Two kinds of package
// have no row, and for both the safe answer is every file in the directory.
// Hashing too much only rebuilds too often; hashing too little reuses a stale
// result.
//
//	code/packages/awk/<name>   awk/<name>       an AWK package
//	code/programs/awk/<name>   awk/programs/... an AWK program
//	code/fixtures/...          unknown/<name>   checked test data with a BUILD
//
// Build output directories are skipped, as everywhere. A symbolic link is
// refused: skipping it would leave what it names out of the hash.
// Any other unclassified package is still refused: an unknown language must
// stop the build, never hash as nothing.

import (
	"errors"
	"io/fs"
	"os"
	"path/filepath"
	"strings"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

// wholeDirectoryProfile is not a language: no registry row can be named it.
const wholeDirectoryProfile = "*"

// wholeDirectoryRoot reports whether pkg is hashed whole, and its
// repository-relative directory if so.
func wholeDirectoryRoot(pkg discovery.Package) (string, bool, error) {
	switch pkg.Language {
	case "awk":
		root, err := exactPackageSourceRoot(pkg)
		return root, err == nil && root != "", err
	case "unknown":
		return repositoryRelativeFixtureRoot(pkg.Path)
	}
	return "", false, nil
}

// refuseLinks fails on a symbolic link or other reparse point below root.
// The walk skips them, so in a package hashed whole a change behind one would
// not change the hash. Build-output directories are not inputs either way.
func refuseLinks(root string) error {
	return filepath.WalkDir(filepath.Clean(root), func(path string, entry fs.DirEntry, err error) error {
		if err != nil {
			return err
		}
		if path == filepath.Clean(root) {
			return nil
		}
		if containsString(languageSourceInputRegistry.UniversalInputs.GeneratedDirectoryComponents, entry.Name()) {
			if entry.IsDir() {
				return filepath.SkipDir
			}
			return nil // a linked build output directory
		}
		info, err := entry.Info()
		if err != nil {
			return err
		}
		if info.Mode()&os.ModeSymlink != 0 || hasWindowsReparsePoint(info) {
			return errors.New("a package hashed whole cannot hold a symbolic link")
		}
		return nil
	})
}

// repositoryRelativeFixtureRoot accepts only a directory below code/fixtures
// of the nearest real Git repository, as the site bridge does for code/sites.
func repositoryRelativeFixtureRoot(packagePath string) (string, bool, error) {
	absolute, err := filepath.Abs(packagePath)
	if err != nil {
		return "", false, err
	}
	repositoryRoot, found, err := findRepositoryRoot(absolute)
	if err != nil || !found {
		return "", false, err
	}
	relative, err := filepath.Rel(repositoryRoot, absolute)
	if err != nil {
		return "", false, err
	}
	candidate := filepath.ToSlash(relative)
	if !strings.HasPrefix(candidate, "code/fixtures/") {
		return "", false, nil
	}
	return candidate, true, validateRepositoryPath(candidate)
}
