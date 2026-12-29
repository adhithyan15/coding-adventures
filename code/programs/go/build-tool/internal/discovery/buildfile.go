package discovery

// Reading BUILD files.
//
// A BUILD file is repository content, so it is read as untrusted input. Opening
// whatever the name leads to is not safe: a FIFO blocks for ever, and a link
// to /dev/zero grows memory until the machine gives out. Every read of a BUILD
// file, here and in the packages that follow discovery, goes through
// ReadBuildFile, and discovery checks every front of a package before anything
// else looks at it.

import (
	"errors"
	"io"
	"io/fs"
	"os"
	"path/filepath"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/pkgmeta"
)

// MaxBuildFileBytes caps a BUILD read. Real ones are a few kilobytes.
const MaxBuildFileBytes = 1 << 20

// ReadBuildFile returns the bytes of the BUILD file at path. Only a regular
// file of at most MaxBuildFileBytes is read: not a link, a pipe or a device.
//
// A missing file is an error matching fs.ErrNotExist. So is a directory, which
// is not a BUILD file: on a case-insensitive file system `build/` answers to
// the name BUILD. Every other refusal is an *os.PathError naming the file.
func ReadBuildFile(path string) ([]byte, error) {
	refuse := func(reason string) ([]byte, error) {
		return nil, &os.PathError{Op: "read BUILD file", Path: path, Err: errors.New(reason)}
	}
	info, err := os.Lstat(path)
	if err != nil {
		return nil, err
	}
	if info.Mode()&os.ModeSymlink != 0 {
		if target, err := os.Stat(path); err == nil && target.IsDir() {
			return nil, &os.PathError{Op: "read BUILD file", Path: path, Err: fs.ErrNotExist}
		}
	}
	if info.IsDir() {
		return nil, &os.PathError{Op: "read BUILD file", Path: path, Err: fs.ErrNotExist}
	}
	if !info.Mode().IsRegular() {
		return refuse("is not a regular file (a link, pipe or device)")
	}
	file, err := os.Open(path)
	if err != nil {
		return nil, err
	}
	defer file.Close()
	// Lstat and Open are two lookups: require the very file Lstat saw.
	opened, err := file.Stat()
	if err != nil {
		return nil, err
	}
	if !opened.Mode().IsRegular() || !os.SameFile(info, opened) {
		return refuse("changed while it was being opened")
	}
	data, err := io.ReadAll(io.LimitReader(file, MaxBuildFileBytes+1))
	if err != nil {
		return nil, err
	}
	if len(data) > MaxBuildFileBytes {
		return refuse("is too large")
	}
	return data, nil
}

// CheckBuildFiles refuses a package directory holding a BUILD front that
// ReadBuildFile would not read, whichever platform the front is for.
func CheckBuildFiles(directory string) error {
	for _, name := range pkgmeta.BuildFrontNames {
		_, err := ReadBuildFile(filepath.Join(directory, name))
		if err != nil && !errors.Is(err, fs.ErrNotExist) {
			return err
		}
	}
	return nil
}
