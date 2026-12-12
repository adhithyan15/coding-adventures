// Package storagewalfrontierreopen recovers a Ready epoch using admitted frontier authority.
package storagewalfrontierreopen

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalfrontieradmission "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-admission"
	storagewalfrontierclear "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-clear"
	storagewalfrontierreconcile "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-reconcile"
	storagewalredoapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply"
)

// Result preserves each admitted authority and stage receipt in order.
type Result struct {
	Snapshot   storagewalfrontieradmission.Snapshot
	Reconciled storagewalfrontierreconcile.BankReport
	Cleared    storagewalfrontierclear.Receipt
	Replayed   storagewalredoapply.Receipt
	Ready      bool
}

// ReopenReady admits a Ready checkpoint/frontier and redo plan, repairs bank
// agreement, clears only the suffix, then applies the captured redo images.
// The caller holds an exclusive stable device interval with no pending writes.
func ReopenReady(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout) (Result, error) {
	snapshot, err := storagewalfrontieradmission.Capture(device, log, data, checkpoint, frontier)
	if err != nil {
		return Result{}, err
	}
	result := Result{Snapshot: snapshot}

	result.Reconciled, err = storagewalfrontierreconcile.ReconcileBank(device, log, data, checkpoint, frontier, snapshot.Frontier.Record)
	if err != nil {
		return result, err
	}

	result.Cleared, err = storagewalfrontierclear.ClearSuffix(device, log, data, snapshot.Frontier.Record.LastCommitLSN)
	if err != nil {
		return result, err
	}

	result.Replayed, err = storagewalredoapply.ApplyPlan(device, data, snapshot.Writes)
	if err != nil {
		return result, err
	}
	result.Ready = true
	return result, nil
}
