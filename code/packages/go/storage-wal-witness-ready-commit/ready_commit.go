// Package storagewalwitnessreadycommit applies a published WAL transaction only
// after its witness is acknowledged in the current Ready checkpoint epoch.
package storagewalwitnessreadycommit

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalredoapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply"
	storagewalwitnesspublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-publication"
)

const maxPortableEpoch uint64 = 9_007_199_254_740_991

// Result retains the exact checkpoint, witnessed publication and data replay
// observations in order. Earlier receipts remain available when a later layer
// refuses.
type Result struct {
	Checkpoint  storagewalcheckpointrecord.Record
	Publication storagewalwitnesspublication.Result
	Data        storagewalredoapply.Receipt
}

// Commit verifies the captured Ready epoch, publishes a complete witnessed WAL
// transaction, then applies its ordinary records to the data layout. The
// caller must hold one stable serialized device interval across this operation.
func Commit(
	device blockdevicecontract.Device,
	log, data, checkpoint storagepagelayout.Layout,
	epoch, txID uint64,
	images []storagewalpreparecommit.PageImage,
) (Result, error) {
	if epoch == 0 || epoch > maxPortableEpoch {
		return Result{}, storagewalreadycommit.ErrInvalidEpoch
	}

	captured, err := storagewalcheckpointcapture.Capture(device, log, data, checkpoint)
	if err != nil {
		return Result{}, err
	}
	selected := captured.Selection.Record
	if selected.Phase == storagewalcheckpointrecord.Resetting {
		return Result{}, storagewalreadycommit.ErrCheckpointResetting
	}
	if selected.Epoch != epoch {
		return Result{}, storagewalreadycommit.ErrCheckpointEpoch
	}

	publication, err := storagewalwitnesspublication.Publish(device, log, data, txID, images)
	result := Result{Checkpoint: selected, Publication: publication}
	if err != nil {
		return result, err
	}

	dataReceipt, err := storagewalredoapply.Replay(device, data, publication.Published.Records)
	result.Data = dataReceipt
	return result, err
}
