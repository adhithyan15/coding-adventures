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
// Build output directories and symbolic links are skipped, as everywhere.
// Any other unclassified package is still refused: an unknown language must
// stop the build, never hash as nothing.

import (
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
