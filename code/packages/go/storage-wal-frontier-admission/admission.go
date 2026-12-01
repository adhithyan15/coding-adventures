// Package storagewalfrontieradmission captures durable checkpoint and frontier authority for WAL redo.
package storagewalfrontieradmission

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-selection"
	storagewalfrontierbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection"
	storagewalfrontiercapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture"
	storagewalfrontierprefix "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-prefix"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalredoplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan"
)

// Snapshot contains the selected durable authorities and detached redo images.
type Snapshot struct {
	Checkpoint storagewalcheckpointselection.Selection
	Frontier   storagewalfrontierbankselection.Selection
	Writes     []storagewalredoplan.RedoWrite
}

// Capture validates all regions, then reads checkpoint, frontier banks and
// exactly the selected frontier's WAL prefix in physical order. The caller
// holds one stable interval on the durable device view.
func Capture(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout) (Snapshot, error) {
	if err := storagewalfrontiercapture.ValidateBank(log, data, checkpoint, frontier); err != nil {
		return Snapshot{}, err
	}

	capturedCheckpoint, err := storagewalcheckpointcapture.Capture(device, log, data, checkpoint)
	if err != nil {
		return Snapshot{}, err
	}
	checkpointRecord := capturedCheckpoint.Selection.Record
	if checkpointRecord.Phase == storagewalcheckpointrecord.Resetting {
		return Snapshot{}, storagewalreadycommit.ErrCheckpointResetting
	}

	capturedFrontier, err := storagewalfrontiercapture.CaptureBank(device, log, data, checkpoint, frontier, checkpointRecord.Epoch)
	if err != nil {
		return Snapshot{}, err
	}

	records, err := storagewalfrontierprefix.Read(device, log, data, capturedFrontier.Record.LastCommitLSN)
	if err != nil {
		return Snapshot{}, err
	}
	writes, err := storagewalredoplan.PlanWithPosition(data, records)
	if err != nil {
		return Snapshot{}, err
	}

	return Snapshot{
		Checkpoint: capturedCheckpoint.Selection,
		Frontier:   capturedFrontier,
		Writes:     writes,
	}, nil
}
