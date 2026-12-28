//go:build unix

package starlark

import (
	"path/filepath"
	"syscall"
	"testing"
)

// Opening a FIFO with no writer blocks; load() must refuse it instead.
func TestLoadRefusesAFIFO(t *testing.T) {
	root := confinedRepo(t)
	if err := syscall.Mkfifo(filepath.Join(root, "pipe.star"), 0o600); err != nil {
		t.Skip("mkfifo:", err)
	}
	loadFails(t, root, "pipe.star", "not a regular file")
}
