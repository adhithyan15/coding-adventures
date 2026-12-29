package cache

import (
	"path/filepath"

	"github.com/adhithyan15/coding-adventures/code/programs/go/build-tool/internal/buildfile"
)

// readBounded is the reader the command hands to the file loaders, rooted here
// at the file's own directory.
func readBounded(path string, maxBytes int) ([]byte, error) {
	return buildfile.Read(filepath.Dir(path), filepath.Base(path), maxBytes)
}

// writeBounded is the writer the command hands to the file savers.
func writeBounded(path string, data []byte) error {
	return buildfile.Write(filepath.Dir(path), filepath.Base(path), data, 0o644)
}
