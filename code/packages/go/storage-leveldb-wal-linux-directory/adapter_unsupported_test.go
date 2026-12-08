//go:build !linux

package storageleveldbwallinuxdirectory

import (
	"errors"
	"os"
	"testing"
)

func TestUnsupportedOpenHasNoEffects(t *testing.T) {
	directory := t.TempDir()
	root, err := os.OpenRoot(directory)
	if err != nil {
		t.Fatal(err)
	}
	adapter, err := Open(root)
	if adapter != nil || !errors.Is(err, ErrUnsupported) {
		t.Fatalf("Open() = (%v,%v)", adapter, err)
	}
	if err := (*Adapter)(nil).RemoveWAL("000004.log"); !errors.Is(err, ErrUnsupported) {
		t.Fatalf("RemoveWAL() = %v, want unsupported", err)
	}
	if err := (*Adapter)(nil).RemoveObservedWAL("0.log"); !errors.Is(err, ErrUnsupported) {
		t.Fatalf("RemoveObservedWAL() = %v, want unsupported", err)
	}
	entries, err := os.ReadDir(directory)
	if err != nil || len(entries) != 0 {
		t.Fatalf("unsupported effects: entries=%v err=%v", entries, err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
}
