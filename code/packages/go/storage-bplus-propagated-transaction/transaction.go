// Package storagebpluspropagatedtransaction commits deeper B+ updates as one Ready WAL transaction.
package storagebpluspropagatedtransaction

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusroottransaction "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-transaction"
	storagebpluswritepropagation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-write-propagation"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
)

// Result reports the proposed tree root and allocation count with the exact Ready-commit receipt.
type Result struct {
	PlannedRootID int64
	Allocations   int
	Commit        storagewalreadycommit.Result
}

// Upsert captures, plans, verifies blank destinations and commits one B+ update.
func Upsert(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, epoch, txID uint64, catalogID int64, key, value []byte, available []int64) (Result, error) {
	snapshot, err := storagebpluscataloglookup.CapturePath(device, data, catalogID, key)
	if err != nil {
		return Result{}, err
	}
	plan, err := storagebpluswritepropagation.Upsert(snapshot, key, value, available)
	if err != nil {
		return Result{}, err
	}
	if plan.Allocations > 0 {
		pager, err := storagepageio.Open(device, data)
		if err != nil {
			return Result{}, err
		}
		for _, pageID := range available[:plan.Allocations] {
			page, err := pager.ReadPage(pageID)
			if err != nil {
				return Result{}, err
			}
			if !allZero(page) {
				return Result{}, storagebplusroottransaction.ErrAllocatedPageOccupied
			}
		}
	}
	commit, err := storagewalreadycommit.Commit(device, log, data, checkpoint, epoch, txID, plan.Images)
	return Result{PlannedRootID: plan.RootID, Allocations: plan.Allocations, Commit: commit}, err
}

func allZero(page []byte) bool {
	for _, octet := range page {
		if octet != 0 {
			return false
		}
	}
	return true
}
