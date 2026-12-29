//go:build !linux

package storageleveldbreadwrite

import (
	"errors"
	"os"
	"path/filepath"
	"testing"

	storageleveldbdirectorylock "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-lock"
	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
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
	boundedDB, boundedReceipt, boundedErr := OpenLockedRootWithWALBudget(root, testLimits(), storageleveldbwalcatalogrecovery.Budget{MaxSelectedFiles: 1})
	if boundedDB.state != nil || boundedReceipt != (storageleveldbwaltailrestore.Receipt{}) || !errors.Is(boundedErr, storageleveldbdirectorylock.ErrUnsupported) {
		t.Fatalf("unsupported bounded open returned state/receipt/error: %v %+v %v", boundedDB.state, boundedReceipt, boundedErr)
	}
	if _, err := root.Open("LOCK"); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("unsupported OpenLockedRootWithWALBudget created LOCK: %v", err)
	}
	boundedRecoveryDB, boundedRecoveryReceipt, boundedRecoveryErr := OpenLockedRootWithRecoveryBudget(root, testLimits(), 1, storageleveldbwalcatalogrecovery.Budget{})
	if boundedRecoveryDB.state != nil || boundedRecoveryReceipt != (storageleveldbwaltailrestore.Receipt{}) || !errors.Is(boundedRecoveryErr, storageleveldbdirectorylock.ErrUnsupported) {
		t.Fatalf("unsupported recovery-bounded open returned state/receipt/error: %v %+v %v", boundedRecoveryDB.state, boundedRecoveryReceipt, boundedRecoveryErr)
	}
	receiptDB, cleanupReceipt, cleanupErr := OpenLockedRootWithRecoveryBudgetReceipt(root, testLimits(), 1, storageleveldbwalcatalogrecovery.Budget{})
	if receiptDB.state != nil || cleanupReceipt != (LockedOpenReceipt{}) || !errors.Is(cleanupErr, storageleveldbdirectorylock.ErrUnsupported) {
		t.Fatalf("unsupported receipt open returned state/receipt/error: %v %+v %v", receiptDB.state, cleanupReceipt, cleanupErr)
	}
	if _, err := root.Open("LOCK"); !errors.Is(err, os.ErrNotExist) {
		t.Fatalf("unsupported OpenLockedRootWithRecoveryBudget created LOCK: %v", err)
	}
	closedRoot, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	if err := closedRoot.Close(); err != nil {
		t.Fatal(err)
	}
	closedBounded, closedBudgetReceipt, closedBudgetErr := OpenLockedRootWithWALBudget(closedRoot, testLimits(), storageleveldbwalcatalogrecovery.Budget{})
	if closedBounded.state != nil || closedBudgetReceipt != (storageleveldbwaltailrestore.Receipt{}) || closedBudgetErr != storageleveldbdirectorylock.ErrUnsupported {
		t.Fatalf("unsupported bounded open inspected closed root: db=%v receipt=%+v err=%v", closedBounded.state, closedBudgetReceipt, closedBudgetErr)
	}
	retainedDB, retryReceipt, retryErr := RetryLockedRoot(closedRoot, testLimits())
	if retainedDB.state != nil || retryReceipt.Bootstrap.Projection != 0 || retryErr != storageleveldbdirectorylock.ErrUnsupported {
		t.Fatalf("unsupported retry touched closed root: db=%v receipt=%+v err=%v", retainedDB.state, retryReceipt, retryErr)
	}
	if _, _, err := RetryLockedRoot(nil, testLimits()); err != storageleveldbdirectorylock.ErrNilRoot {
		t.Fatalf("unsupported nil retry=%v, want ErrNilRoot", err)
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
