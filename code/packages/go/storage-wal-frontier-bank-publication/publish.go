// Package storagewalfrontierbankpublication publishes one new WAL frontier
// rank by completing the first mirror bank before touching the second.
package storagewalfrontierbankpublication

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalfrontierbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection"
	storagewalfrontiercapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture"
	storagewalfrontierreconcile "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-reconcile"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

const maxPortable uint64 = 9_007_199_254_740_991

var (
	ErrReconcileRequired   = errors.New("WAL frontier bank requires reconciliation")
	ErrGenerationExhausted = errors.New("WAL frontier generation is exhausted")
	ErrFrontierChanged     = storagewalfrontierreconcile.ErrFrontierChanged
	ErrCommitLSN           = storagewalfrontierrecord.ErrCommitLSN
)

// Report retains the selected prior bank and the proposed next record. After
// a publication write begins, it also describes the last attempted slot and
// the acknowledged prefix of the four page barriers.
type Report struct {
	Observed        storagewalfrontierbankselection.Selection
	Proposed        storagewalfrontierrecord.Record
	ConfirmedCopies int
	Attempted       bool
	LastSlot        int64
	WrittenBlocks   int64
	Published       bool
}

// Publish validates the selected durable bank and rank before effects, then
// writes and flushes slots 0 through 3 in order. The caller serializes the
// supplied durable device view across checkpoint, WAL and publication work.
func Publish(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, expected storagewalfrontierrecord.Record, nextCommitLSN uint64) (Report, error) {
	observed, err := storagewalfrontiercapture.CaptureBank(device, log, data, checkpoint, frontier, expected.Epoch)
	if err != nil {
		return Report{}, err
	}
	if observed.Record != expected {
		return Report{}, ErrFrontierChanged
	}
	if observed.Matching != ([4]bool{true, true, true, true}) {
		return Report{}, ErrReconcileRequired
	}
	if expected.Generation >= maxPortable {
		return Report{}, ErrGenerationExhausted
	}
	if nextCommitLSN < 2 || nextCommitLSN > maxPortable || nextCommitLSN <= expected.LastCommitLSN {
		return Report{}, ErrCommitLSN
	}
	proposed := storagewalfrontierrecord.Record{
		Epoch: expected.Epoch, Generation: expected.Generation + 1, LastCommitLSN: nextCommitLSN,
	}
	frame, err := storagewalfrontierrecord.Encode(proposed)
	if err != nil {
		return Report{}, err
	}
	pager, err := storagepageio.Open(device, frontier)
	if err != nil {
		return Report{}, err
	}
	span, err := frontier.Span(0)
	if err != nil {
		return Report{}, err
	}
	page := make([]byte, int(span.BytesPerPage))
	copy(page, frame)
	report := Report{Observed: observed, Proposed: proposed}
	for slot := int64(0); slot < 4; slot++ {
		report.Attempted = true
		report.LastSlot = slot
		report.WrittenBlocks, err = pager.WritePage(slot, page)
		if err != nil {
			return report, err
		}
		if err := pager.Flush(); err != nil {
			return report, err
		}
		report.ConfirmedCopies++
	}
	report.Published = true
	return report, nil
}
