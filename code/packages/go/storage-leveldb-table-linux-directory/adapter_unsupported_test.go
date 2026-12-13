//go:build !linux

package storageleveldbtablelinuxdirectory

import (
	"errors"
	"os"
	"testing"
)

func TestUnsupportedOpenHasNoEffects(t *testing.T) {
	base := t.TempDir()
	root, err := os.OpenRoot(base)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if adapter != nil || !errors.Is(err, ErrUnsupported) {
		t.Fatalf("Open(root)=(%v,%v)", adapter, err)
	}
	entries, err := os.ReadDir(base)
	if err != nil || len(entries) != 0 {
		t.Fatalf("unsupported effects: entries=%v err=%v", entries, err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}
