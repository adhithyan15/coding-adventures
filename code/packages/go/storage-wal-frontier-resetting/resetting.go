// Package storagewalfrontierresetting installs a zero-rank frontier while a
// durable Resetting checkpoint continues to authorize restart.
package storagewalfrontierresetting

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointcapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-capture"
	storagewalcheckpointclear "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-clear"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-selection"
	storagewalfrontiercapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture"
	storagewalfrontierprefix "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-prefix"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
)

const maxPortableEpoch uint64 = 9_007_199_254_740_991

var ErrLogNotCleared = errors.New("WAL page is not zero while checkpoint is Resetting")

// Report preserves the selected durable checkpoint and the acknowledged
// prefix of the four frontier-page barriers.
type Report struct {
	Checkpoint      storagewalcheckpointselection.Selection
	Attempted       bool
	LastSlot        int64
	WrittenBlocks   int64
	ConfirmedCopies int
	Prepared        bool
}

// Prepare writes the zero-rank frontier for epoch after confirming that the
// selected checkpoint is Resetting and the complete WAL reservation is zero.
// The caller holds a stable durable device view through epoch advance.
func Prepare(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, epoch uint64) (Report, error) {
	if epoch == 0 || epoch > maxPortableEpoch {
		return Report{}, storagewalreadycommit.ErrInvalidEpoch
	}
	if err := storagewalfrontiercapture.ValidateBank(log, data, checkpoint, frontier); err != nil {
		return Report{}, err
	}

	captured, err := storagewalcheckpointcapture.Capture(device, log, data, checkpoint)
	if err != nil {
		return Report{}, err
	}
	selected := captured.Selection
	if selected.Record.Phase != storagewalcheckpointrecord.Resetting {
		return Report{}, storagewalcheckpointclear.ErrCheckpointNotResetting
	}
	if selected.Record.Epoch != epoch {
		return Report{}, storagewalreadycommit.ErrCheckpointEpoch
	}

	logPager, err := storagepageio.Open(device, log)
	if err != nil {
		return Report{}, err
	}
	for pageID := int64(0); pageID < log.PageCount; pageID++ {
		page, err := logPager.ReadPage(pageID)
		if err != nil {
			return Report{}, storagewalfrontierprefix.SlotError{Page: pageID, Cause: err}
		}
		for _, value := range page {
			if value != 0 {
				return Report{}, storagewalfrontierprefix.SlotError{Page: pageID, Cause: ErrLogNotCleared}
			}
		}
	}

	frame, err := storagewalfrontierrecord.Encode(storagewalfrontierrecord.Record{
		Epoch: epoch, Generation: 1, LastCommitLSN: 0,
	})
	if err != nil {
		return Report{}, err
	}
	span, err := frontier.Span(0)
	if err != nil {
		return Report{}, err
	}
	page := make([]byte, int(span.BytesPerPage))
	copy(page, frame)
	frontierPager, err := storagepageio.Open(device, frontier)
	if err != nil {
		return Report{}, err
	}

	report := Report{Checkpoint: selected}
	for slot := int64(0); slot < 4; slot++ {
		report.Attempted = true
		report.LastSlot = slot
		report.WrittenBlocks, err = frontierPager.WritePage(slot, page)
		if err != nil {
			return report, err
		}
		if err := frontierPager.Flush(); err != nil {
			return report, err
		}
		report.ConfirmedCopies++
	}
	report.Prepared = true
	return report, nil
}
