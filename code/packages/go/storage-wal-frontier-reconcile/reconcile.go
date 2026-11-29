// Package storagewalfrontierreconcile restores dissenting frontier pages after an admitted selection.
package storagewalfrontierreconcile

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalfrontierbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-selection"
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

// BankReport describes the admitted two-bank selection and any ordered repair.
// WrittenBlocks is the prefix for LastSlot; ConfirmedRepairs counts only
// complete page-write barriers that acknowledged.
type BankReport struct {
	Observed         storagewalfrontierbankselection.Selection
	Attempted        bool
	LastSlot         int64
	WrittenBlocks    int64
	ConfirmedRepairs int
	Confirmed        bool
}

// ReconcileBank confirms expected against four durable copies, then repairs
// only dissenting slots in increasing physical order. The caller serializes
// admission, repair and later effects; after any error it must restart and
// repeat admission against a durable device view before retrying.
func ReconcileBank(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout, expected storagewalfrontierrecord.Record) (BankReport, error) {
	observed, err := storagewalfrontiercapture.CaptureBank(device, log, data, checkpoint, frontier, expected.Epoch)
	if err != nil {
		return BankReport{}, err
	}
	if observed.Record != expected {
		return BankReport{}, ErrFrontierChanged
	}
	report := BankReport{Observed: observed}
	if observed.Matching == ([4]bool{true, true, true, true}) {
		report.Confirmed = true
		return report, nil
	}

	pager, err := storagepageio.Open(device, frontier)
	if err != nil {
		return report, err
	}
	span, err := frontier.Span(0)
	if err != nil {
		return report, err
	}
	frame, err := storagewalfrontierrecord.Encode(observed.Record)
	if err != nil {
		return report, err
	}
	page := make([]byte, int(span.BytesPerPage))
	copy(page, frame)
	for slot, matches := range observed.Matching {
		if matches {
			continue
		}
		report.Attempted = true
		report.LastSlot = int64(slot)
		report.WrittenBlocks, err = pager.WritePage(int64(slot), page)
		if err != nil {
			return report, err
		}
		if err := pager.Flush(); err != nil {
			return report, err
		}
		report.ConfirmedRepairs++
	}
	report.Confirmed = true
	return report, nil
}
