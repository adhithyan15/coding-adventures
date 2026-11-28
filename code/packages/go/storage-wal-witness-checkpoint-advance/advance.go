// Package storagewalwitnesscheckpointadvance advances checkpoint epochs after witnessed WAL recovery.
package storagewalwitnesscheckpointadvance

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointadvance "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-advance"
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointclear "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-clear"
	storagewalcheckpointpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-recovery"
	storagewalwitnessreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-reopen"
)

const maxPortableEpoch uint64 = 9_007_199_254_740_991

var (
	ErrTargetEpoch     = storagewalcheckpointadvance.ErrTargetEpoch
	ErrCheckpointOrder = storagewalcheckpointadvance.ErrCheckpointOrder
)

// Report preserves the outgoing checkpoint, replay/reconstruction result and
// each exact publication, clear, and Ready receipt.
type Report struct {
	Observed      storagewalcheckpointrecord.Record
	Replay        storagewalrecovery.Result
	Reconstructed storagewalrecord.Record
	Resetting     storagewalcheckpointpublication.Receipt
	Clear         storagewalcheckpointclear.Receipt
	Ready         storagewalcheckpointpublication.Receipt
}

// Advance authorizes a successor epoch only after the outgoing Ready log is
// completely admitted and replayed. It then publishes Resetting and delegates
// the already-authorized clear/Ready continuation to the established Advance.
func Advance(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, target uint64) (Report, error) {
	if target == 0 || target > maxPortableEpoch {
		return Report{}, ErrTargetEpoch
	}
	captured, err := storagewalcheckpointcapture.Capture(device, log, data, checkpoint)
	if err != nil {
		return Report{}, err
	}
	observed := captured.Selection.Record
	report := Report{Observed: observed}

	switch observed.Phase {
	case storagewalcheckpointrecord.Ready:
		if observed.Epoch == target {
			report.Ready = storagewalcheckpointpublication.Receipt{
				Slot:           captured.Selection.Slot,
				Confirmed:      true,
				AlreadyCurrent: true,
			}
			return report, nil
		}
		if observed.Epoch == maxPortableEpoch || target != observed.Epoch+1 {
			return report, ErrCheckpointOrder
		}
		opened, err := storagewalwitnessreopen.Reopen(device, log, data, checkpoint)
		report.Replay = opened.Replay
		report.Reconstructed = opened.Reconstructed
		if err != nil {
			return report, err
		}
		resetting := storagewalcheckpointrecord.Record{
			Phase:       storagewalcheckpointrecord.Resetting,
			Epoch:       target,
			PreviousLSN: opened.Replay.LastLSN,
		}
		report.Resetting, err = storagewalcheckpointpublication.Publish(device, log, data, checkpoint, resetting)
		if err != nil {
			return report, err
		}
	case storagewalcheckpointrecord.Resetting:
		if observed.Epoch != target {
			return report, ErrCheckpointOrder
		}
	default:
		return report, ErrCheckpointOrder
	}

	continued, err := storagewalcheckpointadvance.Advance(device, log, data, checkpoint, target)
	report.Clear = continued.Clear
	report.Ready = continued.Ready
	return report, err
}
