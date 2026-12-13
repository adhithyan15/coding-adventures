//go:build !linux

package storageleveldbbootstraplinuxassess

import (
	"errors"
	"os"
	"testing"

	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
)

func TestAssessRootUnsupportedHasNoFilesystemEffects(t *testing.T) {
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()
	got, err := AssessRoot(root, 64, 1024)
	if !errors.Is(err, storageleveldbdirectorylock.ErrUnsupported) || got != (Assessment{}) {
		t.Fatalf("AssessRoot=(%+v,%v)", got, err)
	}
	if _, err := root.Open("LOCK"); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("unsupported assessment created LOCK: %v", err)
	}
	if session, err := Begin(root, 64, 1024); session != nil || !errors.Is(err, storageleveldbdirectorylock.ErrUnsupported) {
		t.Fatalf("unsupported Begin=(%v,%v)", session, err)
	}
	if _, err := root.Open("LOCK"); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("unsupported Begin created LOCK: %v", err)
	}
}
