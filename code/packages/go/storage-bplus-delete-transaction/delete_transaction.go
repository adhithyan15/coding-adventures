// Package storagebplusdeletetransaction commits one routed B+ leaf deletion through the Ready WAL.
package storagebplusdeletetransaction

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusdeleteplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-delete-plan"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
)

// Result records the proposed deletion and exact Ready-epoch commit outcome.
type Result struct {
	PlannedRemoval bool
	Commit         storagewalreadycommit.Result
}

// Delete captures and validates the route, plans the leaf edit, then commits
// its single image only when a matching Ready checkpoint authorizes the WAL.
func Delete(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, epoch, txID uint64, catalogID int64, key []byte) (Result, error) {
	snapshot, err := storagebpluscataloglookup.CapturePath(device, data, catalogID, key)
	if err != nil {
		return Result{}, err
	}
	plan, err := storagebplusdeleteplan.Delete(snapshot, key)
	if err != nil {
		return Result{}, err
	}
	if !plan.Removed {
		return Result{}, nil
	}
	committed, err := storagewalreadycommit.Commit(device, log, data, checkpoint, epoch, txID, plan.Images)
	return Result{PlannedRemoval: true, Commit: committed}, err
}
