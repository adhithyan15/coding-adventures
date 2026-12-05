//go:build !linux

package storageleveldbreadwrite

import (
	"errors"
	"os"
	"path/filepath"
	"testing"

	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbwaltailrestore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-tail-restore"
)

func TestOpenLockedRootUnsupportedHasNoDatabaseEffects(t *testing.T) {
	path := t.TempDir()
	if err := os.WriteFile(filepath.Join(path, "CURRENT"), []byte("MISSING\n"), 0600); err != nil { t.Fatal(err) }
	root, err := os.OpenRoot(path)
	if err != nil { t.Fatal(err) }
	defer root.Close()
	db, receipt, err := OpenLockedRoot(root, testLimits())
	if db.state != nil || receipt != (storageleveldbwaltailrestore.Receipt{}) { t.Fatalf("unsupported open published state: %v %+v", db.state, receipt) }
	if !errors.Is(err, storageleveldbdirectorylock.ErrUnsupported) { t.Fatalf("error=%v, want ErrUnsupported", err) }
	if _, err := root.Open("LOCK"); !errors.Is(err, os.ErrNotExist) { t.Fatalf("unsupported OpenLockedRoot created LOCK: %v", err) }
}
