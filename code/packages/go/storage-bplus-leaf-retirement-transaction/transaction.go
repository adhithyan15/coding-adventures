// Package storagebplusleafretirementtransaction publishes an empty-right-leaf retirement through the Ready WAL.
package storagebplusleafretirementtransaction

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebplusemptyrightleafcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-empty-right-leaf-capture"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
)

// Result reports retirement only after every Ready commit and data replay step acknowledges.
type Result struct {
	Retired     bool
	RetiredPage int64
	Commit      storagewalreadycommit.Result
}

// Retire captures the selected empty leaf and publishes its left-leaf and
// parent replacements in one Ready-gated WAL transaction.
func Retire(
	device blockdevicecontract.Device,
	log, data, checkpoint storagepagelayout.Layout,
	epoch, txID uint64,
	catalogID int64,
	key []byte,
) (Result, error) {
	plan, err := storagebplusemptyrightleafcapture.Plan(device, data, catalogID, key)
	if err != nil {
		return Result{}, err
	}
	committed, err := storagewalreadycommit.Commit(device, log, data, checkpoint, epoch, txID, plan.Images)
	if err != nil {
		return Result{Commit: committed}, err
	}
	return Result{Retired: true, RetiredPage: plan.RetiredPage, Commit: committed}, nil
}
