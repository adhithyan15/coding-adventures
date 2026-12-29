package resolver

// Reading manifests
// =================
//
// The resolver reads package manifests before anything has reviewed them, and a
// pull request author chooses what is at those paths. A plain os.ReadFile
// follows a committed symlink wherever it points, with no size limit:
//
//	what was committed                      what os.ReadFile does
//	--------------------------------------  -----------------------------------
//	demo/pyproject.toml -> /dev/zero        allocates until the machine is out
//	                                        of memory
//	demo/pyproject.toml -> ../../../secret  reads a file from outside the
//	                                        repository
//	demo/pyproject.toml, 3 GiB of text      reads all 3 GiB
//
// So the resolver opens nothing itself. It is handed a RepoFiles (in
// production, internal/buildfile rooted at the checkout), and there are three
// possible answers to "give me this manifest":
//
//	answer   meaning                                    what the parser does
//	-------  -----------------------------------------  ----------------------
//	bytes    a regular file, in the repository, small   parses it
//	absent   there is no such file                      no edges, as before
//	refused  anything else: a loop, a device, a FIFO,   the whole resolution
//	         no permission, a way out, too large        fails, naming the file
//
// "Refused" must never be mistaken for "absent": a manifest that silently
// contributes no edges is a package that silently stops being rebuilt.

import (
	"errors"
	"io/fs"
	"path/filepath"
	"syscall"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/buildfile"
)

// maxManifestBytes bounds every manifest without a cap of its own. The largest
// one in the repository is a Cargo.toml of about 43 KiB.
const maxManifestBytes = buildfile.MaxBytes

// RepoFiles is all the resolver needs from the repository: a bounded read.
//
// name is relative to the repository root. An implementation must refuse a
// name that leaves the repository, anything but a regular file, and a file
// longer than maxBytes (never truncate it). A missing file is fs.ErrNotExist.
// validator.DiskFiles is the production implementation.
type RepoFiles interface {
	ReadFile(name string, maxBytes int) ([]byte, error)
}

const metadataUnreadable = "METADATA_UNREADABLE"

// MetadataReadError reports a manifest that is there but was not read.
// Manifest is repository-relative.
type MetadataReadError struct {
	Code     string
	Manifest string
	Err      error
}

func (err *MetadataReadError) Error() string {
	return err.Code + ": manifest=" + err.Manifest + ": " + err.Err.Error()
}

func (err *MetadataReadError) Unwrap() error { return err.Err }

// manifests is one resolution's view of the repository. It remembers the first
// refusal, so that the line-by-line parsers can stay about parsing and the
// resolution still fails.
type manifests struct {
	root     string // the checkout, as the package paths spell it
	realRoot string // the same directory with symlinks resolved
	files    RepoFiles
	refused  error
}

func newManifests(repoRoot string, files RepoFiles) *manifests {
	realRoot, err := realDirectory(repoRoot)
	if err != nil {
		realRoot = repoRoot
	}
	return &manifests{root: repoRoot, realRoot: realRoot, files: files}
}

// bytes reads the manifest at the host path. A path outside the repository
// keeps its ".." and is refused by the RepoFiles.
func (m *manifests) bytes(path string, maxBytes int) ([]byte, error) {
	name, err := filepath.Rel(m.root, path)
	if err != nil || !filepath.IsLocal(name) {
		// Cargo path entries are followed through their physical
		// directory, which differs from root when the checkout itself lies
		// behind a symlink (macOS /tmp).
		if physical, physicalErr := filepath.Rel(m.realRoot, path); physicalErr == nil && filepath.IsLocal(physical) {
			name, err = physical, nil
		}
	}
	if err != nil {
		return nil, err
	}
	return m.files.ReadFile(filepath.ToSlash(name), maxBytes)
}

// read returns a manifest's content. found is false both when the file is
// absent and when it was refused; a refusal is also recorded for err().
func (m *manifests) read(path string) (data []byte, found bool) {
	data, err := m.bytes(path, maxManifestBytes)
	if err == nil {
		return data, true
	}
	// ENOTDIR: a parent directory is a file, so there is nothing here.
	absent := errors.Is(err, fs.ErrNotExist) || errors.Is(err, syscall.ENOTDIR)
	if !absent && m.refused == nil {
		m.refused = &MetadataReadError{Code: metadataUnreadable, Manifest: repositoryManifestPath(path), Err: err}
	}
	return nil, false
}

// err is the first refusal, or nil.
func (m *manifests) err() error { return m.refused }
