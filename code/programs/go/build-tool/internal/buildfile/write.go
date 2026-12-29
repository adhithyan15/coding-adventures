package buildfile

// Writing the tool's own files
// ============================
//
// The tool writes a few files into the checkout (the build cache, the build
// plan), and a pull request chooses what is already at those names. The usual
// "write path.tmp, rename it over path" follows a committed link:
//
//	what was committed                      os.WriteFile(path+".tmp") does
//	--------------------------------------  -----------------------------------
//	.build-cache.json.tmp -> ../../secret   overwrites a file outside the
//	                                        checkout
//
// Write instead makes a new file under a name nobody can have committed
// (random, and O_EXCL refuses a name that exists, link or not), then renames
// it over the destination. Rename replaces a directory entry; it never writes
// through one. On Linux and macOS a link at the destination is replaced
// itself and its target is untouched. Windows' rename replaces a file link the
// same way and fails on a directory link or junction. Either way a destination
// that is not a regular file is refused before anything is written.

import (
	"crypto/rand"
	"errors"
	"io/fs"
	"os"
	"path/filepath"
)

// Write atomically replaces the file name, relative to root, with data. A file
// already there keeps its permissions; a new one gets perm. Nothing is written
// if name leaves root or is there as anything but a regular file.
func Write(root, name string, data []byte, perm fs.FileMode) (err error) {
	name = filepath.FromSlash(name)
	if !filepath.IsLocal(name) {
		return errors.New("path must stay inside the repository")
	}
	opened, err := os.OpenRoot(root)
	if err != nil {
		return err
	}
	defer opened.Close()

	if info, err := opened.Lstat(name); err == nil {
		if !info.Mode().IsRegular() {
			return errors.New("refusing to replace it: not a regular file")
		}
		perm = info.Mode().Perm()
	} else if !errors.Is(err, fs.ErrNotExist) {
		return err
	}

	temporary := name + "." + rand.Text() + ".tmp"
	file, err := opened.OpenFile(temporary, os.O_WRONLY|os.O_CREATE|os.O_EXCL, 0o600)
	if err != nil {
		return err
	}
	defer func() {
		if err != nil {
			_ = opened.Remove(temporary)
		}
	}()
	// Chmod, because the mode given to OpenFile is narrowed by the umask.
	_, writeErr := file.Write(data)
	if err := errors.Join(writeErr, file.Chmod(perm), file.Sync(), file.Close()); err != nil {
		return err
	}
	return opened.Rename(temporary, name)
}
