//go:build !linux

package storageleveldbbootstraplinuxretry

import (
	"errors"
	"os"
	"path/filepath"
	"testing"

	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
)

func TestApplyRootFailsClosedWithoutCreatingEntries(t *testing.T) {
	path := t.TempDir()
	foreign := filepath.Join(path, "foreign")
	if err := os.WriteFile(foreign, []byte("preserve"), 0600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	_, session, err := ApplyRootWithSession(root, 64, 1024)
	if !errors.Is(err, storageleveldbdirectorylock.ErrUnsupported) {
		t.Fatalf("ApplyRoot error=%v", err)
	}
	if session != nil {
		t.Fatal("unsupported call returned a session")
	}
	if _, err := ApplyRoot(root, 64, 1024); !errors.Is(err, storageleveldbdirectorylock.ErrUnsupported) {
		t.Fatalf("ApplyRoot error with closed root=%v", err)
	}
	entries, err := os.ReadDir(path)
	if err != nil || len(entries) != 1 || entries[0].Name() != "foreign" {
		t.Fatalf("unsupported operation changed namespace: entries=%v err=%v", entries, err)
	}
	if _, err := ApplyRoot(nil, 64, 1024); err != storageleveldbdirectorylock.ErrNilRoot {
		t.Fatalf("nil root error=%v", err)
	}
}
