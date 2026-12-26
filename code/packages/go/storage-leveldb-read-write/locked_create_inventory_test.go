package storageleveldbreadwrite

import (
	"errors"
	"fmt"
	"io"
	"io/fs"
	"os"
	"path/filepath"
	"reflect"
	"runtime"
	"testing"

	storageboundeddirectorylisting "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bounded-directory-listing"
	storageleveldbbootstrapplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-bootstrap-plan"
)

type createInventoryEntry string

func (entry createInventoryEntry) Name() string         { return string(entry) }
func (createInventoryEntry) IsDir() bool                { return false }
func (createInventoryEntry) Type() fs.FileMode          { return 0 }
func (createInventoryEntry) Info() (fs.FileInfo, error) { return nil, errors.New("unused entry info") }

type createInventoryStream struct {
	entries    []fs.DirEntry
	position   int
	readErr    error
	closeErr   error
	closeCalls int
	requests   []int
}

func (stream *createInventoryStream) ReadDir(n int) ([]fs.DirEntry, error) {
	stream.requests = append(stream.requests, n)
	if stream.readErr != nil {
		return stream.entries, stream.readErr
	}
	if stream.position == len(stream.entries) {
		return nil, io.EOF
	}
	end := min(stream.position+n, len(stream.entries))
	entries := stream.entries[stream.position:end]
	stream.position = end
	return entries, nil
}

func (stream *createInventoryStream) Close() error {
	stream.closeCalls++
	return stream.closeErr
}

func inventoryOpen(stream storageboundeddirectorylisting.Stream, openErr error) storageboundeddirectorylisting.OpenFunc {
	return func() (storageboundeddirectorylisting.Stream, error) { return stream, openErr }
}

func inventoryEntries(names ...string) []fs.DirEntry {
	entries := make([]fs.DirEntry, len(names))
	for index, name := range names {
		entries[index] = createInventoryEntry(name)
	}
	return entries
}

func TestFreshCreateBoundedInventoryCapBoundariesAndDuplicates(t *testing.T) {
	if err := checkFreshCreateDirectoryBoundedWithOpen(inventoryOpen(&createInventoryStream{}, nil), 0); err != nil {
		t.Fatalf("empty zero cap: %v", err)
	}
	zeroOverflow := &createInventoryStream{entries: inventoryEntries("LOCK")}
	if err := checkFreshCreateDirectoryBoundedWithOpen(inventoryOpen(zeroOverflow, nil), 0); err != storageboundeddirectorylisting.ErrEntryLimit || zeroOverflow.closeCalls != 1 || !reflect.DeepEqual(zeroOverflow.requests, []int{1}) {
		t.Fatalf("zero overflow=(%v,close=%d,requests=%v)", err, zeroOverflow.closeCalls, zeroOverflow.requests)
	}

	entries := inventoryEntries("LOCK", "LOCK", storageleveldbbootstrapplan.CurrentName)
	duplicateOverflow := &createInventoryStream{entries: entries}
	if err := checkFreshCreateDirectoryBoundedWithOpen(inventoryOpen(duplicateOverflow, nil), 2); err != storageboundeddirectorylisting.ErrEntryLimit || duplicateOverflow.closeCalls != 1 {
		t.Fatalf("raw duplicate count=(%v,close=%d)", err, duplicateOverflow.closeCalls)
	}
	exact := &createInventoryStream{entries: entries}
	if err := checkFreshCreateDirectoryBoundedWithOpen(inventoryOpen(exact, nil), 3); err != nil || exact.closeCalls != 1 || !reflect.DeepEqual(exact.requests, []int{4, 1}) {
		t.Fatalf("exact cap=(%v,close=%d,requests=%v)", err, exact.closeCalls, exact.requests)
	}

	maxCap := &createInventoryStream{entries: inventoryEntries("LOCK")}
	if err := checkFreshCreateDirectoryBoundedWithOpen(inventoryOpen(maxCap, nil), ^uint64(0)); err != nil || maxCap.closeCalls != 1 || !reflect.DeepEqual(maxCap.requests, []int{128, 128}) {
		t.Fatalf("MaxUint64 cap=(%v,close=%d,requests=%v)", err, maxCap.closeCalls, maxCap.requests)
	}
}

func TestFreshCreateBoundedInventorySortedValidationAndErrorPrecedence(t *testing.T) {
	foreign := &createInventoryStream{entries: inventoryEntries("z-foreign", "a-foreign")}
	err := checkFreshCreateDirectoryBoundedWithOpen(inventoryOpen(foreign, nil), 2)
	var entryErr *ExistingDirectoryEntryError
	if !errors.As(err, &entryErr) || entryErr.Name != "a-foreign" || foreign.closeCalls != 1 {
		t.Fatalf("sorted foreign refusal=(%v,%+v,close=%d)", err, entryErr, foreign.closeCalls)
	}

	openErr := errors.New("inventory open refused")
	closeErr := errors.New("close after open refusal")
	openFailure := &createInventoryStream{entries: inventoryEntries("LOCK"), closeErr: closeErr}
	if err := checkFreshCreateDirectoryBoundedWithOpen(inventoryOpen(openFailure, openErr), 1); err != openErr || openFailure.closeCalls != 1 {
		t.Fatalf("stream plus open error=(%v,close=%d), want exact open error", err, openFailure.closeCalls)
	}

	readErr := errors.New("inventory read refused")
	readFailure := &createInventoryStream{entries: inventoryEntries("LOCK"), readErr: readErr, closeErr: closeErr}
	if err := checkFreshCreateDirectoryBoundedWithOpen(inventoryOpen(readFailure, nil), 1); err != readErr || readFailure.closeCalls != 1 {
		t.Fatalf("read error precedence=(%v,close=%d)", err, readFailure.closeCalls)
	}

	closeFailure := &createInventoryStream{entries: inventoryEntries("LOCK"), closeErr: closeErr}
	if err := checkFreshCreateDirectoryBoundedWithOpen(inventoryOpen(closeFailure, nil), 1); err != closeErr || closeFailure.closeCalls != 1 {
		t.Fatalf("close error=(%v,close=%d)", err, closeFailure.closeCalls)
	}
}

func TestFreshCreateBoundedInventoryOpenRefusalFromClosedRoot(t *testing.T) {
	root, err := os.OpenRoot(t.TempDir())
	if err != nil {
		t.Fatal(err)
	}
	if err := root.Close(); err != nil {
		t.Fatal(err)
	}
	if err := checkFreshCreateDirectoryBounded(root, 1); err == nil {
		t.Fatal("closed root opened inventory stream")
	}
}

func FuzzFreshCreateBoundedInventory(f *testing.F) {
	f.Add(uint8(0), []byte{})
	f.Add(uint8(1), []byte{0})
	f.Add(uint8(3), []byte{0, 0, 0})
	f.Add(uint8(2), []byte{1, 0, 1})
	f.Fuzz(func(t *testing.T, capByte uint8, raw []byte) {
		if len(raw) > 48 {
			return
		}
		capEntries := uint64(capByte % 50)
		names := make([]string, len(raw))
		foreign := false
		for index, value := range raw {
			if value%2 == 0 {
				names[index] = "LOCK"
			} else {
				names[index] = fmt.Sprintf("foreign-%02d", value)
				foreign = true
			}
		}
		stream := &createInventoryStream{entries: inventoryEntries(names...)}
		err := checkFreshCreateDirectoryBoundedWithOpen(inventoryOpen(stream, nil), capEntries)
		if uint64(len(names)) > capEntries {
			if err != storageboundeddirectorylisting.ErrEntryLimit {
				t.Fatalf("count=%d cap=%d got=%v", len(names), capEntries, err)
			}
		} else if foreign {
			var entryErr *ExistingDirectoryEntryError
			if !errors.As(err, &entryErr) {
				t.Fatalf("within cap count=%d cap=%d got=%v", len(names), capEntries, err)
			}
		} else if err != nil {
			t.Fatalf("allowed count=%d cap=%d got=%v", len(names), capEntries, err)
		}
		if stream.closeCalls != 1 {
			t.Fatalf("close calls=%d", stream.closeCalls)
		}
	})
}

func TestCreateLockedRootWithDirectoryBudgetReceiptCountsLockAndStopsBeforeBootstrap(t *testing.T) {
	if runtime.GOOS != "linux" {
		t.Skip("directory-lock creation is Linux only")
	}
	if _, receipt, err := CreateLockedRootWithDirectoryBudgetReceipt(nil, testLimits(), 0); err != ErrNilDirectory || receipt != (CreateLockedReceipt{}) {
		t.Fatalf("nil root=(receipt=%+v,err=%v)", receipt, err)
	}
	path := t.TempDir()
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()

	_, receipt, err := CreateLockedRootWithDirectoryBudgetReceipt(root, testLimits(), 0)
	if !errors.Is(err, storageboundeddirectorylisting.ErrEntryLimit) || !receipt.Acquisition.LeaseTransferred || !receipt.DirectoryLease.CloseAttempted || receipt.BootstrapAdapter.Acquired || receipt.OpenAttempted {
		t.Fatalf("zero cap refusal=(receipt=%+v,err=%v)", receipt, err)
	}
	entries, err := os.ReadDir(path)
	if err != nil || len(entries) != 1 || entries[0].Name() != "LOCK" {
		t.Fatalf("zero cap entries=%v err=%v, want only retained LOCK entry", entries, err)
	}

	// Exact cap one admits the one entry the lease already created.
	db, receipt, err := CreateLockedRootWithDirectoryBudgetReceipt(root, testLimits(), 1)
	if err != nil || !receipt.DirectoryLease.Transferred || !receipt.OpenAttempted {
		t.Fatalf("exact cap create=(receipt=%+v,err=%v)", receipt, err)
	}
	if err := db.Close(); err != nil {
		t.Fatal(err)
	}
}

func TestCreateLockedRootWithDirectoryBudgetReceiptPreservesForeignEntries(t *testing.T) {
	if runtime.GOOS != "linux" {
		t.Skip("directory-lock creation is Linux only")
	}
	path := t.TempDir()
	foreignPath := filepath.Join(path, "foreign")
	if err := os.WriteFile(foreignPath, []byte("keep"), 0600); err != nil {
		t.Fatal(err)
	}
	root, err := os.OpenRoot(path)
	if err != nil {
		t.Fatal(err)
	}
	defer root.Close()

	_, overCapReceipt, err := CreateLockedRootWithDirectoryBudgetReceipt(root, testLimits(), 1)
	if err != storageboundeddirectorylisting.ErrEntryLimit || !overCapReceipt.DirectoryLease.CloseAttempted || overCapReceipt.BootstrapAdapter.Acquired || overCapReceipt.OpenAttempted {
		t.Fatalf("one-over create=(receipt=%+v,err=%v)", overCapReceipt, err)
	}
	if _, err := os.Stat(foreignPath); err != nil {
		t.Fatalf("foreign entry changed/removed: %v", err)
	}

	_, foreignReceipt, err := CreateLockedRootWithDirectoryBudgetReceipt(root, testLimits(), 2)
	var existing *ExistingDirectoryEntryError
	if !errors.As(err, &existing) || existing.Name != "foreign" || !foreignReceipt.DirectoryLease.CloseAttempted || foreignReceipt.BootstrapAdapter.Acquired || foreignReceipt.OpenAttempted {
		t.Fatalf("within-cap foreign refusal=(receipt=%+v,err=%v)", foreignReceipt, err)
	}
}
