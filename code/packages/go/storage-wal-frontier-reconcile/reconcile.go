// Package storagewalfrontierreconcile restores a dissenting frontier page after a quorum read.
package storagewalfrontierreconcile

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalfrontiercapture "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-capture"
	storagewalfrontierquorum "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-quorum"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

var ErrFrontierChanged = errors.New("selected WAL frontier differs from the admitted record")

// Report retains the selected quorum and describes a repair attempt. Confirmed
// means all copies were already equal or the one-page repair barrier acknowledged.
type Report struct {
	Observed      storagewalfrontierquorum.Selection
	Attempted     bool
	Slot          int64
	WrittenBlocks int64
	Confirmed     bool
}

// Reconcile confirms expected's quorum, then writes only its dissenting page.
// The caller serializes the device from WAL admission through reconciliation;
// after any error it must obtain a fresh durable device view before retrying.
func Reconcile(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, expected storagewalfrontierrecord.Record) (Report, error) {
	observed, err := storagewalfrontiercapture.Capture(device, log, data, checkpoint, frontier, expected.Epoch)
	if err != nil {
		return Report{}, err
	}
	if observed.Record != expected {
		return Report{}, ErrFrontierChanged
	}
	report := Report{Observed: observed}
	if observed.Matching == ([3]bool{true, true, true}) {
		report.Confirmed = true
		return report, nil
	}

	slot := int64(0)
	for observed.Matching[slot] {
		slot++
	}
	pager, err := storagepageio.Open(device, frontier)
	if err != nil {
		return report, err
	}
	span, err := frontier.Span(slot)
	if err != nil {
		return report, err
	}
	frame, err := storagewalfrontierrecord.Encode(observed.Record)
	if err != nil {
		return report, err
	}
	page := make([]byte, int(span.BytesPerPage))
	copy(page, frame)
	report.Attempted = true
	report.Slot = slot
	report.WrittenBlocks, err = pager.WritePage(slot, page)
	if err != nil {
		return report, err
	}
	if err := pager.Flush(); err != nil {
		return report, err
	}
	report.Confirmed = true
	return report, nil
}
