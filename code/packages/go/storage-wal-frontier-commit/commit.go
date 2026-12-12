// Package storagewalfrontiercommit appends, publishes and replays one transaction
// only after a complete four-copy WAL frontier publication.
package storagewalfrontiercommit

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalfrontieradmission "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-admission"
	storagewalfrontierappendadmission "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-append-admission"
	storagewalfrontierbankpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-publication"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalpublishcommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-publish-commit"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalredoapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply"
)

const maxPortable uint64 = 9_007_199_254_740_991

// Result preserves each completed stage's exact snapshot and lower receipt.
type Result struct {
	Before   storagewalfrontieradmission.Snapshot
	Log      storagewalpublishcommit.Result
	Frontier storagewalfrontierbankpublication.Report
	Data     storagewalredoapply.Receipt
	Applied  bool
}

// Commit appends one transaction, publishes its new rank to all four frontier
// pages, and only then applies its page images. The caller holds one stable
// exclusive interval with no unrelated pending writes.
func Commit(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, epoch, txID uint64, images []storagewalpreparecommit.PageImage) (Result, error) {
	if epoch == 0 || epoch > maxPortable {
		return Result{}, storagewalreadycommit.ErrInvalidEpoch
	}

	snapshot, err := storagewalfrontierappendadmission.Capture(device, log, data, checkpoint, frontier)
	if err != nil {
		return Result{}, err
	}
	if snapshot.Checkpoint.Record.Epoch != epoch {
		return Result{}, storagewalreadycommit.ErrCheckpointEpoch
	}
	if snapshot.Frontier.Record.Generation >= maxPortable {
		return Result{}, storagewalfrontierbankpublication.ErrGenerationExhausted
	}

	result := Result{Before: snapshot}
	result.Log, err = storagewalpublishcommit.Publish(device, log, data, txID, images)
	if err != nil {
		return result, err
	}

	result.Frontier, err = storagewalfrontierbankpublication.Publish(
		device, log, data, checkpoint, frontier, snapshot.Frontier.Record, result.Log.LastLSN,
	)
	if err != nil {
		return result, err
	}

	result.Data, err = storagewalredoapply.Replay(device, data, result.Log.Committed)
	if err != nil {
		return result, err
	}
	result.Applied = true
	return result, nil
}
