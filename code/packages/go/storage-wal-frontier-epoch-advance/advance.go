// Package storagewalfrontierepochadvance composes redo, checkpoint phase
// changes, WAL clearing, and a banked frontier reset into one epoch transition.
package storagewalfrontierepochadvance

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointadvance "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-advance"
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointclear "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-clear"
	storagewalcheckpointpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-selection"
	storagewalfrontiercapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture"
	storagewalfrontierreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-reopen"
	storagewalfrontierresetting "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-resetting"
)

const maxPortableEpoch uint64 = 9_007_199_254_740_991

// Report retains the checkpoint decision and the exact receipt from each stage.
type Report struct {
	Observed  storagewalcheckpointselection.Selection
	Reopen    storagewalfrontierreopen.Result
	Resetting storagewalcheckpointpublication.Receipt
	Clear     storagewalcheckpointclear.Receipt
	Prepared  storagewalfrontierresetting.Report
	Ready     storagewalcheckpointpublication.Receipt
}

// Advance completes the old epoch's redo before publishing Resetting for the
// target. It then clears the WAL, installs four baseline frontier copies, and
// publishes Ready. The caller holds one stable exclusive device interval.
func Advance(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, target uint64) (Report, error) {
	if target == 0 || target > maxPortableEpoch {
		return Report{}, storagewalcheckpointadvance.ErrTargetEpoch
	}
	if err := storagewalfrontiercapture.ValidateBank(log, data, checkpoint, frontier); err != nil {
		return Report{}, err
	}
	captured, err := storagewalcheckpointcapture.Capture(device, log, data, checkpoint)
	if err != nil {
		return Report{}, err
	}
	selected := captured.Selection
	report := Report{Observed: selected}

	resetting := selected.Record
	switch selected.Record.Phase {
	case storagewalcheckpointrecord.Ready:
		if selected.Record.Epoch == target {
			report.Ready = storagewalcheckpointpublication.Receipt{
				Slot: selected.Slot, Confirmed: true, AlreadyCurrent: true,
			}
			return report, nil
		}
		if selected.Record.Epoch >= maxPortableEpoch || target != selected.Record.Epoch+1 {
			return Report{}, storagewalcheckpointadvance.ErrCheckpointOrder
		}

		report.Reopen, err = storagewalfrontierreopen.ReopenReady(device, log, data, checkpoint, frontier)
		if err != nil {
			return report, err
		}
		resetting = storagewalcheckpointrecord.Record{
			Phase:       storagewalcheckpointrecord.Resetting,
			Epoch:       target,
			PreviousLSN: report.Reopen.Snapshot.Frontier.Record.LastCommitLSN,
		}
		report.Resetting, err = storagewalcheckpointpublication.Publish(device, log, data, checkpoint, resetting)
		if err != nil {
			return report, err
		}
	case storagewalcheckpointrecord.Resetting:
		if selected.Record.Epoch != target {
			return Report{}, storagewalcheckpointadvance.ErrCheckpointOrder
		}
	default:
		return Report{}, storagewalcheckpointadvance.ErrCheckpointOrder
	}

	report.Clear, err = storagewalcheckpointclear.Clear(device, log, data, checkpoint)
	if err != nil {
		return report, err
	}
	report.Prepared, err = storagewalfrontierresetting.Prepare(device, log, data, checkpoint, frontier, target)
	if err != nil {
		return report, err
	}
	ready := storagewalcheckpointrecord.Record{
		Phase:       storagewalcheckpointrecord.Ready,
		Epoch:       target,
		PreviousLSN: resetting.PreviousLSN,
	}
	report.Ready, err = storagewalcheckpointpublication.Publish(device, log, data, checkpoint, ready)
	if err != nil {
		return report, err
	}
	return report, nil
}
