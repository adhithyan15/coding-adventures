// Package storagebplusroottransaction coordinates root planning with one Ready-epoch WAL commit.
package storagebplusroottransaction

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagebplusrootwriteplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-write-plan"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
)

var (
	ErrCatalogOccupied       = errors.New("B+ root transaction catalog is occupied")
	ErrAllocatedPageOccupied = errors.New("B+ root transaction allocation target is occupied")
)

// Result identifies the proposed root and preserves the exact lower WAL receipt.
type Result struct {
	PlannedRootID int64
	Commit        storagewalreadycommit.Result
}

// Seed initializes a vacant catalog and a zero destination as one WAL transaction.
func Seed(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, epoch, txID uint64, catalogID, rootID int64) (Result, error) {
	pager, err := storagepageio.Open(device, data)
	if err != nil {
		return Result{}, err
	}
	catalogPage, err := pager.ReadPage(catalogID)
	if err != nil {
		return Result{}, err
	}
	catalog, err := storagebplusrootpage.Decode(catalogPage)
	if err != nil {
		return Result{}, err
	}
	if catalog.Present {
		return Result{}, ErrCatalogOccupied
	}
	plan, err := storagebplusrootwriteplan.Seed(int64(len(catalogPage)), catalogID, rootID)
	if err != nil {
		return Result{}, err
	}
	rootPage, err := pager.ReadPage(rootID)
	if err != nil {
		return Result{}, err
	}
	if !allZero(rootPage) {
		return Result{}, ErrAllocatedPageOccupied
	}
	committed, err := storagewalreadycommit.Commit(device, log, data, checkpoint, epoch, txID, plan.Images)
	return Result{PlannedRootID: plan.RootID, Commit: committed}, err
}

// Upsert edits the single root leaf or publishes its first split transactionally.
func Upsert(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, epoch, txID uint64, destinations storagebplusrootwriteplan.Destinations, key, value []byte) (Result, error) {
	pager, err := storagepageio.Open(device, data)
	if err != nil {
		return Result{}, err
	}
	catalogPage, err := pager.ReadPage(destinations.Catalog)
	if err != nil {
		return Result{}, err
	}
	catalog, err := storagebplusrootpage.Decode(catalogPage)
	if err != nil {
		return Result{}, err
	}
	if !catalog.Present {
		return Result{}, storagebplusrootwriteplan.ErrRootMissing
	}
	if catalog.PageID == destinations.Catalog {
		return Result{}, storagebplusrootwriteplan.ErrPageAlias
	}
	rootPage, err := pager.ReadPage(catalog.PageID)
	if err != nil {
		return Result{}, err
	}
	plan, err := storagebplusrootwriteplan.Upsert(catalogPage, rootPage, key, value, destinations)
	if err != nil {
		return Result{}, err
	}
	if len(plan.Images) == 4 {
		for _, target := range [...]int64{destinations.RightLeaf, destinations.NewRoot} {
			page, readErr := pager.ReadPage(target)
			if readErr != nil {
				return Result{}, readErr
			}
			if !allZero(page) {
				return Result{}, ErrAllocatedPageOccupied
			}
		}
	}
	committed, err := storagewalreadycommit.Commit(device, log, data, checkpoint, epoch, txID, plan.Images)
	return Result{PlannedRootID: plan.RootID, Commit: committed}, err
}

func allZero(page []byte) bool {
	for _, octet := range page {
		if octet != 0 {
			return false
		}
	}
	return true
}
