// Package buildfile reads the files that describe a build: BUILD files and the
// files they load(). It also writes the tool's own files (write.go).
//
// A pull request author controls what is at these paths, and the build tool
// reads them before anything has reviewed them. So one reader is shared by
// discovery, the Starlark evaluator and the validators, and it refuses three
// things:
//
//   - A path that leaves the repository, lexically or through a symlink.
//   - Anything but a regular file. A device never ends and a FIFO never starts.
//   - A file larger than the caller's limit.
package buildfile

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"strconv"
)

// MaxBytes bounds a BUILD file and a load()ed file. It is the interpreter's
// source limit; the largest BUILD file in the repository is about 30 KiB.
const MaxBytes = 1 << 20

// ReadPath reads the BUILD file at path, which must lie under root.
func ReadPath(root, path string) ([]byte, error) {
	name, err := filepath.Rel(root, path)
	if err != nil {
		return nil, err
	}
	return Read(root, name, MaxBytes)
}

// tree is the part of *os.Root the reader needs. It is a parameter of
// readFrom so that a test can supply the failures, and the changes between
// two looks at a file, that a real filesystem does not produce on demand.
type tree interface {
	Stat(name string) (fs.FileInfo, error)
	open(name string) (openFile, error)
}

// openFile is what the reader does with a file once it has one.
type openFile interface {
	io.ReadCloser
	Stat() (fs.FileInfo, error)
}

// rootTree is the tree on disk.
type rootTree struct{ *os.Root }

func (r rootTree) open(name string) (openFile, error) {
	file, err := r.OpenFile(name, os.O_RDONLY|openNonBlocking, 0)
	if err != nil {
		return nil, err // not a nil *os.File inside a non-nil interface
	}
	return file, nil
}

// Read reads at most maxBytes of the regular file name, relative to root.
//
// The file is opened through os.Root. (filepath.IsLocal alone only looks at
// the text: a committed "up -> .." walks straight out.)
func Read(root, name string, maxBytes int) ([]byte, error) {
	name = filepath.FromSlash(name)
	if !filepath.IsLocal(name) {
		return nil, errors.New("path must stay inside the repository")
	}
	opened, err := os.OpenRoot(root)
	if err != nil {
		return nil, err
	}
	defer opened.Close()
	return readFrom(rootTree{opened}, name, maxBytes)
}

// readFrom is Read on an already opened tree.
func readFrom(files tree, name string, maxBytes int) ([]byte, error) {
	// Looked at before opening, because opening some things has effects, and
	// again on the open file, which may have been swapped in between.
	notRegular := errors.New("not a regular file")
	if info, err := files.Stat(name); err != nil {
		return nil, err
	} else if !info.Mode().IsRegular() {
		return nil, notRegular
	}
	file, err := files.open(name)
	if err != nil {
		return nil, err
	}
	defer file.Close()
	if info, err := file.Stat(); err != nil {
		return nil, err
	} else if !info.Mode().IsRegular() {
		return nil, notRegular
	}
	data, err := io.ReadAll(io.LimitReader(file, int64(maxBytes)+1))
	if err != nil {
		return nil, err
	}
	if len(data) > maxBytes {
		return nil, errors.New("file is larger than " + strconv.Itoa(maxBytes) + " bytes")
	}
	return data, nil
}
