// Package storagewalredoapply replays admitted WAL page-image plans through page I/O.
package storagewalredoapply

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalredoplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan"
)

// Receipt reports completed image barriers or the exact image operation that
// interrupted replay. PageID and RecordLSN are zero after complete replay.
type Receipt struct {
	AcknowledgedWrites int
	Interrupted        bool
	PageID             int64
	RecordLSN          uint64
	WrittenBlocks      int64
}

// Replay admits a record history and applies its committed page images.
// Existing layout and transaction refusal order is preserved.
func Replay(device blockdevicecontract.Device, layout storagepagelayout.Layout, records []storagewalrecord.Record) (Receipt, error) {
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		return Receipt{}, err
	}
	plan, err := storagewalredoplan.Plan(layout, records)
	if err != nil {
		return Receipt{}, err
	}
	return replayPlan(pager, plan)
}

// ApplyPlan preflights an admitted redo plan completely before writing any
// page. The caller holds both the plan and durable device view stable.
func ApplyPlan(device blockdevicecontract.Device, layout storagepagelayout.Layout, writes []storagewalredoplan.RedoWrite) (Receipt, error) {
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		return Receipt{}, err
	}
	for _, write := range writes {
		if write.Record.Kind != storagewalrecord.WritePageImage {
			return Receipt{}, storagewalredoplan.ErrRecordKind
		}
		span, err := layout.Span(write.Record.PageID)
		if err != nil {
			return Receipt{}, err
		}
		if int64(len(write.Record.Image)) != span.BytesPerPage {
			return Receipt{}, storagewalredoplan.ErrImageWidth
		}
	}
	return replayPlan(pager, writes)
}

// replayPlan is the shared physical page-write/barrier loop for both public
// entry points. Callers complete their respective admission before reaching it.
func replayPlan(pager storagepageio.Pager, plan []storagewalredoplan.RedoWrite) (Receipt, error) {
	var receipt Receipt
	for _, write := range plan {
		written, err := pager.WritePage(write.Record.PageID, write.Record.Image)
		if err == nil {
			err = pager.Flush()
		}
		if err != nil {
			return Receipt{
				AcknowledgedWrites: receipt.AcknowledgedWrites,
				Interrupted:        true,
				PageID:             write.Record.PageID,
				RecordLSN:          write.Record.LSN,
				WrittenBlocks:      written,
			}, err
		}
		receipt.AcknowledgedWrites++
	}
	return receipt, nil
}
