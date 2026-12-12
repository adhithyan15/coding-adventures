// Package storagewalfrontierprefix reads the WAL prefix protected by an
// admitted durable frontier commit rank.
package storagewalfrontierprefix

import (
	"errors"
	"fmt"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewaldatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
)

var (
	ErrFrontierRank  = errors.New("frontier commit rank is outside the WAL reservation")
	ErrMissingRecord = errors.New("frontier protects a vacant WAL slot")
	ErrCommitAnchor  = errors.New("frontier WAL prefix does not end with Commit")
)

// SlotError identifies the zero-based WAL page whose read or contents failed.
type SlotError struct {
	Page  int64
	Cause error
}

func (err SlotError) Error() string { return fmt.Sprintf("WAL page %d: %v", err.Page, err.Cause) }
func (err SlotError) Unwrap() error { return err.Cause }

// Read returns precisely the ordinary WAL records at ranks 1 through the
// committed frontier. It reads no pages beyond lastCommitLSN and performs no
// device writes or flushes. The caller keeps the supplied device view stable.
func Read(device blockdevicecontract.Device, log, data storagepagelayout.Layout, lastCommitLSN uint64) ([]storagewalrecord.Record, error) {
	if err := storagewaldatalayout.Validate(log, data); err != nil {
		return nil, err
	}
	if lastCommitLSN != 0 && (lastCommitLSN < 2 || lastCommitLSN > uint64(log.PageCount)) {
		return nil, ErrFrontierRank
	}
	pager, err := storagepageio.Open(device, log)
	if err != nil {
		return nil, err
	}
	if lastCommitLSN == 0 {
		return nil, nil
	}
	records := make([]storagewalrecord.Record, 0, int(lastCommitLSN))
	for pageID := int64(0); pageID < int64(lastCommitLSN); pageID++ {
		page, err := pager.ReadPage(pageID)
		if err != nil {
			return nil, SlotError{Page: pageID, Cause: err}
		}
		record, present, err := storagewalpageslot.DecodePage(page)
		if err != nil {
			return nil, SlotError{Page: pageID, Cause: err}
		}
		if !present {
			return nil, SlotError{Page: pageID, Cause: ErrMissingRecord}
		}
		if record.LSN != uint64(pageID)+1 {
			return nil, SlotError{Page: pageID, Cause: storagewalscan.ErrSequence}
		}
		if pageID == int64(lastCommitLSN)-1 && record.Kind != storagewalrecord.CommitTransaction {
			return nil, SlotError{Page: pageID, Cause: ErrCommitAnchor}
		}
		records = append(records, record)
	}
	return records, nil
}
