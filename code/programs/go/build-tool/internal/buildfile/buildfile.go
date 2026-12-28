// Package buildfile reads the files that describe a build: BUILD files and the
// files they load().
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

// Read reads at most maxBytes of the regular file name, relative to root.
//
// The file is opened through os.Root. (filepath.IsLocal alone only looks at
// the text: a committed "up -> .." walks straight out.)
func Read(root, name string, maxBytes int) ([]byte, error) {
	name = filepath.FromSlash(name)
	if !filepath.IsLocal(name) {
		return nil, errors.New("path must stay inside the repository")
	}
	tree, err := os.OpenRoot(root)
	if err != nil {
		return nil, err
	}
	defer tree.Close()

	// Looked at before opening, because opening some things has effects, and
	// again on the open file, which may have been swapped in between.
	notRegular := errors.New("not a regular file")
	if info, err := tree.Stat(name); err != nil {
		return nil, err
	} else if !info.Mode().IsRegular() {
		return nil, notRegular
	}
	file, err := tree.OpenFile(name, os.O_RDONLY|openNonBlocking, 0)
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
