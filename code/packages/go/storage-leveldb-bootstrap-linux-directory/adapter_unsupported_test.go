//go:build !linux

package storageleveldbbootstraplinuxdirectory

import (
	"errors"
	"os"
	"testing"
)

func TestUnsupportedOpenHasNoFilesystemEffects(t *testing.T) {
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()
	if _, err := Open(root); !errors.Is(err, ErrUnsupported) {
		t.Fatalf("Open error=%v", err)
	}
	if _, err := root.Open("CURRENT"); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("unsupported Open created a file: %v", err)
	}
}
