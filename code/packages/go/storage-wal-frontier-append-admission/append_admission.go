// Package storagewalfrontierappendadmission admits append only after the
// selected Ready frontier is fully reconciled and every later WAL page is empty.
package storagewalfrontierappendadmission

import (
	"errors"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalfrontieradmission "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-admission"
	storagewalfrontierbankpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-bank-publication"
	storagewalfrontierprefix "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-prefix"
)

var ErrUnclearedSuffix = errors.New("WAL suffix contains bytes beyond the selected frontier")

// Capture admits a Ready checkpoint/frontier and its protected redo plan, then
// requires every page after the commit rank to be raw-zero before append.
// The caller keeps the durable device view stable through any later append.
func Capture(device blockdevicecontract.Device, log, data, checkpoint, frontier storagepagelayout.Layout) (storagewalfrontieradmission.Snapshot, error) {
	snapshot, err := storagewalfrontieradmission.Capture(device, log, data, checkpoint, frontier)
	if err != nil {
		return storagewalfrontieradmission.Snapshot{}, err
	}
	if snapshot.Frontier.Matching != ([4]bool{true, true, true, true}) {
		return storagewalfrontieradmission.Snapshot{}, storagewalfrontierbankpublication.ErrReconcileRequired
	}

	pager, err := storagepageio.Open(device, log)
	if err != nil {
		return storagewalfrontieradmission.Snapshot{}, err
	}
	for pageID := int64(snapshot.Frontier.Record.LastCommitLSN); pageID < log.PageCount; pageID++ {
		page, err := pager.ReadPage(pageID)
		if err != nil {
			return storagewalfrontieradmission.Snapshot{}, storagewalfrontierprefix.SlotError{Page: pageID, Cause: err}
		}
		for _, value := range page {
			if value != 0 {
				return storagewalfrontieradmission.Snapshot{}, storagewalfrontierprefix.SlotError{Page: pageID, Cause: ErrUnclearedSuffix}
			}
		}
	}
	return snapshot, nil
}
