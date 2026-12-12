// Package storagebpluspagereuse clears one retired page before publishing its
// reusable ownership cell through the admitted WAL transaction.
package storagebpluspagereuse

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagebpluspagereuseplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-reuse-plan"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagewalappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit"
	storagewalpublishcommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-publish-commit"
	storagewalredoapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply"
)

// Result keeps the clear and ownership-commit receipts even when a later
// barrier refuses. Reusable, PageID, and Ownership are set only after the
// committed ownership image has been durably replayed.
type Result struct {
	Checkpoint     storagewalcheckpointrecord.Record
	ClearAttempted bool
	WrittenBlocks  int64
	Cleared        bool
	Commit         storagewalcommit.Result
	Reusable       bool
	PageID         int64
	Ownership      storagepagelifecycle.State
}

// Reuse prepares the complete tree/WAL/ownership plan before it writes. It
// clears the retired data page and acknowledges that barrier before appending
// the ownership transaction. The caller serializes the device and allocator
// view and ensures no prior reader can still access the retired generation.
func Reuse(device blockdevicecontract.Device, log, data, checkpoint storagepagelayout.Layout, request storagebpluspagereuseplan.Request) (Result, error) {
	plan, err := storagebpluspagereuseplan.Prepare(device, log, data, checkpoint, request)
	if err != nil {
		return Result{}, err
	}
	result := Result{Checkpoint: plan.Checkpoint}

	pager, err := storagepageio.Open(device, data)
	if err != nil {
		return result, err
	}
	span, err := data.Span(plan.PageID)
	if err != nil {
		return result, err
	}
	zeroPage := make([]byte, int(span.BytesPerPage))
	result.ClearAttempted = true
	result.WrittenBlocks, err = pager.WritePage(plan.PageID, zeroPage)
	if err != nil {
		return result, err
	}
	if err := pager.Flush(); err != nil {
		return result, err
	}
	result.Cleared = true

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
	result.Reusable = true
	result.PageID = plan.PageID
	result.Ownership = plan.Ownership
	return result, nil
}
