//go:build linux && amd64

package source

import (
	"os"
	"path/filepath"
	"strings"
	"syscall"
	"testing"
)

func TestReadNativeRegularBoundedRootedAdmission(t *testing.T) {
	root := t.TempDir()
	file := filepath.Join(root, "fixture")
	if err := os.WriteFile(file, []byte("fixture bytes"), 0o600); err != nil {
		t.Fatal(err)
	}
	b, err := ReadNativeRegular(file, int64(len("fixture bytes")))
	if err != nil || string(b) != "fixture bytes" {
		t.Fatalf("exact limit read=%q err=%v", b, err)
	}
	if _, err := ReadNativeRegular(file, int64(len("fixture bytes")-1)); err == nil {
		t.Fatal("limit plus one accepted")
	}
	if _, err := ReadNativeRegular(root+"/../"+filepath.Base(root)+"/fixture", 100); err == nil {
		t.Fatal("raw parent component was normalized and accepted")
	}
	symlink := filepath.Join(root, "link")
	if err := os.Symlink(file, symlink); err != nil {
		t.Fatal(err)
	}
	if _, err := ReadNativeRegular(symlink, 100); err == nil {
		t.Fatal("leaf symlink accepted")
	}
	if err := syscall.Mkfifo(filepath.Join(root, "fifo"), 0o600); err != nil {
		t.Fatal(err)
	}
	if _, err := ReadNativeRegular(filepath.Join(root, "fifo"), 100); err == nil {
		t.Fatal("FIFO accepted")
	}
	linkedRoot := filepath.Join(root, "linked")
	if err := os.Symlink(root, linkedRoot); err != nil {
		t.Fatal(err)
	}
	if _, err := ReadNativeRegular(filepath.Join(linkedRoot, "fixture"), 100); err == nil || !strings.Contains(err.Error(), "ancestor") {
		t.Fatalf("ancestor symlink err=%v", err)
	}
}
