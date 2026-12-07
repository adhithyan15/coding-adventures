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
	const current = "MISSING\n"
	path := t.TempDir()
	if err := os.WriteFile(filepath.Join(path, "CURRENT"), []byte(current), 0600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()
	db, receipt, err := OpenLockedRoot(root, testLimits())
	if db.state != nil || receipt != (storageleveldbwaltailrestore.Receipt{}) {
		t.Fatalf("unsupported open published state: %v %+v", db.state, receipt)
	}
	if !errors.Is(err, storageleveldbdirectorylock.ErrUnsupported) {
		t.Fatalf("error=%v, want ErrUnsupported", err)
	}
	if _, err := root.Stat("LOCK"); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("unsupported OpenLockedRoot created LOCK: %v", err)
	}
	db, createReceipt, err := CreateLockedRoot(root, testLimits())
	if db.state != nil || createReceipt != (CreateReceipt{}) {
		t.Fatalf("unsupported create returned state/receipt: %v %+v", db.state, createReceipt)
	}
	if !errors.Is(err, storageleveldbdirectorylock.ErrUnsupported) {
		t.Fatalf("CreateLockedRoot error=%v, want directory-lock ErrUnsupported", err)
	}
	gotCurrent, err := root.ReadFile("CURRENT")
	if err != nil || string(gotCurrent) != current {
		t.Fatalf("unsupported locked operations changed CURRENT: contents=%q, err=%v", gotCurrent, err)
	}
	for _, name := range []string{"LOCK", "MANIFEST-000001", "000002.log", "000001.dbtmp"} {
		if _, err := root.Stat(name); !errors.Is(err, os.ErrNotExist) {
			t.Fatalf("unsupported CreateLockedRoot affected %s: %v", name, err)
		}
	}
}
