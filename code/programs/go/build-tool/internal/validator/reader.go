package validator

// Reading what a pull request controls
// ====================================
//
// The validators run in the detect job of every pull request, so the author of
// the pull request chooses what is at every path they open. A plain
// os.ReadFile there follows a committed symlink wherever it points and reads
// until the end of the file:
//
//	what was committed           what os.ReadFile does
//	───────────────────────────  ──────────────────────────────────────
//	BUILD -> /dev/zero           never reaches the end; out of memory
//	x.sh  -> /dev/stdin          may block for ever
//	x.rs  -> ../../outside       reads a file that is not the repository's
//	a 2 GiB x.rs                 reads all of it
//
// So every validator read goes through internal/buildfile, either as RepoFiles
// or as discovery's Package.ReadBuildFile (or through readStableRegularFile in
// package_roots.go, which is stricter still). A refusal is always reported: a file the check could not look at has not
// passed the check.

import (
	"errors"
	"io/fs"
	"path/filepath"
	"sort"
	"strings"
	"syscall"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/buildfile"
	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/discovery"
)

const (
	// maxMetadataFileBytes bounds BUILD files, scripts and manifests.
	maxMetadataFileBytes = buildfile.MaxBytes
	// maxRustSourceBytes is larger because this repository has generated Rust
	// sources of several MiB.
	maxRustSourceBytes = 16 << 20
	// maxWorkflowBytes bounds .github/workflows/ci.yml, which is already
	// close to half of maxMetadataFileBytes.
	maxWorkflowBytes = 4 << 20
)

// RepoFiles is all the validators need from the repository: a bounded read.
//
// name is relative to the repository root. An implementation must refuse a
// name that leaves the repository, anything but a regular file, and a file
// longer than maxBytes (never truncate it). A missing file is fs.ErrNotExist.
type RepoFiles interface {
	ReadFile(name string, maxBytes int) ([]byte, error)
}

// DiskFiles is the RepoFiles of the checkout at repoRoot, and grants nothing
// outside it.
func DiskFiles(repoRoot string) RepoFiles { return diskFiles{repoRoot} }

type diskFiles struct{ root string }

func (d diskFiles) ReadFile(name string, maxBytes int) ([]byte, error) {
	return buildfile.Read(d.root, name, maxBytes)
}

// absent reports that there is no file to look at: it was deleted from the
// working tree, or one of its parent directories is now a file.
func absent(err error) bool {
	return errors.Is(err, fs.ErrNotExist) || errors.Is(err, syscall.ENOTDIR)
}

// reader reads files by host path and remembers every refusal, once per path.
type reader struct {
	root    string
	files   RepoFiles
	refused map[string]string
}

func newReader(root string, files RepoFiles) *reader {
	return &reader{root: root, files: files, refused: map[string]string{}}
}

// read returns the file's content. ok is false when there is nothing to check:
// the file is absent, or it was refused and the refusal has been recorded.
func (r *reader) read(path string, maxBytes int) (data []byte, ok bool) {
	name, err := filepath.Rel(r.root, path)
	if err == nil {
		data, err = r.files.ReadFile(filepath.ToSlash(name), maxBytes)
	}
	if err == nil {
		return data, true
	}
	r.record(path, err)
	return nil, false
}

// record notes that path could not be read. An absent file is not a refusal.
func (r *reader) record(path string, err error) {
	if !absent(err) {
		r.refused[path] = filepath.ToSlash(path) + ": cannot be read for validation: " + err.Error()
	}
}

// problems lists the refusals in a stable order.
func (r *reader) problems() []string {
	found := make([]string, 0, len(r.refused))
	for _, problem := range r.refused {
		found = append(found, problem)
	}
	sort.Strings(found)
	return found
}

// unreadFiles is the error for files a scan could not look at, or nil.
func unreadFiles(check string, unread []string) error {
	if len(unread) == 0 {
		return nil
	}
	sort.Strings(unread)
	return errors.New(check + " validation failed: these files could not be scanned " +
		"(commit a regular file of reasonable size that lies in the repository):\n  - " +
		strings.Join(unread, "\n  - "))
}

// validationRoot is the directory ValidateBuildFiles may read within: the
// repository root, that is the parent of the "code" directory. A package may
// itself contain a directory called "code", so the shortest candidate wins.
// Packages outside any "code" directory are confined to the deepest directory
// that holds all their parents.
func validationRoot(packages []discovery.Package) string {
	root := ""
	for _, pkg := range packages {
		found := inferRepoRootFromPackagePath(pkg.Path)
		if found != "" && (root == "" || len(found) < len(root)) {
			root = found
		}
	}
	if root != "" {
		return root
	}
	for _, pkg := range packages {
		parent := filepath.Dir(filepath.Clean(pkg.Path))
		if root == "" {
			root = parent
		}
		for !within(root, parent) && filepath.Dir(root) != root {
			root = filepath.Dir(root)
		}
	}
	return root
}

// within reports whether path is dir or lies under it, by spelling.
func within(dir, path string) bool {
	rel, err := filepath.Rel(dir, path)
	return err == nil && (rel == "." || filepath.IsLocal(rel))
}
