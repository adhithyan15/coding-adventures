// Package storagewalfrontierrecovery dispatches recovery by durable checkpoint phase.
package storagewalfrontierrecovery

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointadvance "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-advance"
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-selection"
	storagewalfrontiercapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture"
	storagewalfrontierepochadvance "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-epoch-advance"
	storagewalfrontierreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-reopen"
)

// Report retains the durable authority and the one recovery path it selected.
type Report struct {
	Observed storagewalcheckpointselection.Selection
	Reopen   storagewalfrontierreopen.Result
	Advance  storagewalfrontierepochadvance.Report
	Ready    bool
}

// Recover dispatches a fresh durable device view to Ready replay or Resetting
// epoch completion. The caller holds an exclusive stable interval throughout.
func Recover(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout) (Report, error) {
	if err := storagewalfrontiercapture.ValidateBank(log, data, checkpoint, frontier); err != nil {
		return Report{}, err
	}
	captured, err := storagewalcheckpointcapture.Capture(device, log, data, checkpoint)
	if err != nil {
		return Report{}, err
	}

	selected := captured.Selection
	report := Report{Observed: selected}
	switch selected.Record.Phase {
	case storagewalcheckpointrecord.Ready:
		report.Reopen, err = storagewalfrontierreopen.ReopenReady(device, log, data, checkpoint, frontier)
	case storagewalcheckpointrecord.Resetting:
		report.Advance, err = storagewalfrontierepochadvance.Advance(device, log, data, checkpoint, frontier, selected.Record.Epoch)
	default:
		return report, storagewalcheckpointadvance.ErrCheckpointOrder
	}
	if err != nil {
		return report, err
	}
	report.Ready = true
	return report, nil
}
