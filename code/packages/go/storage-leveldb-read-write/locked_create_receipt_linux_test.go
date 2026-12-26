package storageleveldbreadwrite

import (
	"os"
	"testing"
)

func TestCreateLockedRootWithReceiptNativeAcquisitionAndTransfer(t *testing.T) {
	requireLinuxLockProfile(t)
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()

	db, receipt, err := CreateLockedRootWithReceipt(root, testLimits())
	if err != nil {
		t.Fatalf("CreateLockedRootWithReceipt: %v", err)
	}
	if !receipt.Acquisition.HandleAcquired || !receipt.Acquisition.LeaseTransferred || receipt.Acquisition.CloseAttempted {
		t.Fatalf("lower acquisition receipt=%+v", receipt.Acquisition)
	}
	if !receipt.DirectoryLease.Acquired || !receipt.DirectoryLease.Transferred || receipt.DirectoryLease.CloseAttempted {
		t.Fatalf("outer lease receipt=%+v", receipt.DirectoryLease)
	}
	if !receipt.BootstrapAdapter.Acquired || !receipt.BootstrapAdapter.CloseAttempted || receipt.BootstrapAdapter.CloseError != nil {
		t.Fatalf("bootstrap adapter receipt=%+v", receipt.BootstrapAdapter)
	}
	if !receipt.OpenAttempted || !receipt.RotationAdapter.Acquired || !receipt.RotationAdapter.Transferred {
		t.Fatalf("open/rotation receipt=%+v", receipt)
	}
	if err := db.Close(); err != nil {
		t.Fatalf("DB.Close: %v", err)
	}
}
