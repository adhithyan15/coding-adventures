// Package storagebplusownedretirementcommit publishes one B+ leaf and ownership retirement transaction.
package storagebplusownedretirementcommit

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebplusownedretirementplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-owned-retirement-plan"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagewalappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit"
	storagewalpublishcommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-publish-commit"
	storagewalredoapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply"
)

// Result withholds retirement fields until all three data barriers acknowledge.
type Result struct {
	Checkpoint  storagewalcheckpointrecord.Record
	Commit      storagewalcommit.Result
	Retired     bool
	RetiredPage int64
	Ownership   storagepagelifecycle.State
}

// Retire prepares and publishes the Ready-gated five-record transaction, then replays its images.
// The caller holds the serialized device/tree interval through publication and necessary recovery.
func Retire(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, request storagebplusownedretirementplan.Request) (Result, error) {
	plan, err := storagebplusownedretirementplan.Prepare(device, log, data, checkpoint, request)
	if err != nil {
		return Result{}, err
	}
	result := Result{Checkpoint: plan.Checkpoint}
	published := storagewalpublishcommit.Result{}
	for _, record := range plan.Records {
		appendReceipt, appendErr := storagewalappend.Append(device, log, record)
		published.LastLSN = record.LSN
		published.LastAppend = appendReceipt
		if appendErr != nil {
			result.Commit.Log = published
			return result, appendErr
		}
		published.AcknowledgedRecords++
	}
	published.Committed = plan.Records
	result.Commit.Log = published

	dataReceipt, replayErr := storagewalredoapply.Replay(device, data, plan.Records)
	result.Commit.Data = dataReceipt
	if replayErr != nil {
		return result, replayErr
	}
	result.Retired = true
	result.RetiredPage = plan.RetiredPage
	result.Ownership = plan.Ownership
	return result, nil
}
