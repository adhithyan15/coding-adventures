// Package storagewalwitnessreopen reopens a durable checkpoint with witnessed WAL recovery.
package storagewalwitnessreopen

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointadvance "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-advance"
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-recovery"
	storagewalredoapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply"
	storagewalreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation"
	storagewalwitnessrecoveryplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-recovery-plan"
)

// Result preserves the selected durable checkpoint, completed Ready state,
// exact replay/reset receipts, and a narrowly reconstructed commit if used.
type Result struct {
	Observed      storagewalcheckpointrecord.Record
	Ready         storagewalcheckpointrecord.Record
	Replay        storagewalrecovery.Result
	Reconstructed storagewalrecord.Record
	Resume        storagewalcheckpointadvance.Report
}

// Reopen captures the selected checkpoint once and follows its durable phase.
// Ready recovery captures and admits the entire mixed WAL before applying redo.
func Reopen(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout) (Result, error) {
	captured, err := storagewalcheckpointcapture.Capture(device, log, data, checkpoint)
	if err != nil {
		return Result{}, err
	}

	observed := captured.Selection.Record
	result := Result{Observed: observed}
	switch observed.Phase {
	case storagewalcheckpointrecord.Ready:
		_, pages, err := storagewalreservation.CapturePages(device, log)
		if err != nil {
			return result, err
		}
		plan, err := storagewalwitnessrecoveryplan.Admit(data, pages)
		if err != nil {
			return result, err
		}
		result.Reconstructed = plan.Reconstructed
		replay, err := storagewalredoapply.Replay(device, data, plan.Records)
		if err != nil {
			result.Replay = storagewalrecovery.Result{Replay: replay}
			return result, err
		}
		result.Replay = storagewalrecovery.Result{Replay: replay, LastLSN: plan.LastLSN}
		result.Ready = observed
		return result, nil
	case storagewalcheckpointrecord.Resetting:
		result.Resume, err = storagewalcheckpointadvance.Advance(device, log, data, checkpoint, observed.Epoch)
		if err != nil {
			return result, err
		}
		result.Ready = storagewalcheckpointrecord.Record{
			Phase:       storagewalcheckpointrecord.Ready,
			Epoch:       observed.Epoch,
			PreviousLSN: observed.PreviousLSN,
		}
		return result, nil
	default:
		// Capture admits only the checkpoint record's two declared phases.
		return Result{}, storagewalcheckpointrecord.ErrPhase
	}
}
