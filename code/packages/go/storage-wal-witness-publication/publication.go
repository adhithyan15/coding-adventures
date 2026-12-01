// Package storagewalwitnesspublication publishes a prepared WAL transaction
// and its adjacent acknowledgement witness through ordered page barriers.
package storagewalwitnesspublication

import (
	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append"
	storagewaldatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
	storagewalwitnesspage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-page"
	storagewalwitnessprepare "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-prepare"
	storagewalwitnessscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-scan"
)

// Result reports per-slot durability acknowledgement and the last attempted
// append. Published is nonzero only when every record and the witness have
// been acknowledged.
type Result struct {
	AcknowledgedSlots int
	LastLSN           uint64
	LastAppend        storagewalappend.Receipt
	Published         storagewalwitnessprepare.Plan
}

// Publish captures and validates the complete WAL suffix, prepares and
// encodes a transaction plus its witness, then writes and flushes each slot
// exactly once in physical order.
func Publish(
	device blockdevicecontract.Device,
	log, data storagepagelayout.Layout,
	txID uint64,
	images []storagewalpreparecommit.PageImage,
) (Result, error) {
	if err := storagewaldatalayout.Validate(log, data); err != nil {
		return Result{}, err
	}

	pager, rawPages, err := storagewalreservation.CapturePages(device, log)
	if err != nil {
		return Result{}, err
	}
	scan, err := storagewalwitnessscan.ScanPages(rawPages)
	if err != nil {
		return Result{}, err
	}
	if scan.Tail == storagewalscan.Damaged {
		return Result{}, &storagewalappend.DamagedTailError{Page: scan.TailPage, Cause: scan.Cause}
	}

	plan, err := storagewalwitnessprepare.Prepare(log, data, scan.Entries, txID, images)
	if err != nil {
		return Result{}, err
	}
	pageBytes := log.BlocksPerPage * log.Geometry.BytesPerBlock
	return publishPlan(pager, scan.TailPage, pageBytes, plan)
}

func publishPlan(pager storagepageio.Pager, firstPage, pageBytes int64, plan storagewalwitnessprepare.Plan) (Result, error) {
	encoded, err := encodePlan(pageBytes, plan)
	if err != nil {
		return Result{}, err
	}
	return publishEncoded(pager, firstPage, encoded, plan)
}

func encodePlan(pageBytes int64, plan storagewalwitnessprepare.Plan) ([][]byte, error) {
	encoded := make([][]byte, len(plan.Records)+1)
	for index, record := range plan.Records {
		page, err := storagewalpageslot.EncodePage(pageBytes, record)
		if err != nil {
			return nil, err
		}
		encoded[index] = page
	}
	witness, err := storagewalwitnesspage.EncodePage(pageBytes, plan.Witness)
	if err != nil {
		return nil, err
	}
	encoded[len(encoded)-1] = witness
	return encoded, nil
}

func publishEncoded(
	pager storagepageio.Pager,
	firstPage int64,
	encoded [][]byte,
	plan storagewalwitnessprepare.Plan,
) (Result, error) {
	result := Result{}
	for index, page := range encoded {
		lsn := plan.Witness.LSN
		if index < len(plan.Records) {
			lsn = plan.Records[index].LSN
		}
		written, err := pager.WritePage(firstPage+int64(index), page)
		receipt := storagewalappend.Receipt{
			Attempted:     true,
			Page:          firstPage + int64(index),
			WrittenBlocks: written,
		}
		result.LastLSN = lsn
		result.LastAppend = receipt
		if err != nil {
			return result, err
		}
		if err := pager.Flush(); err != nil {
			return result, err
		}
		result.LastAppend.Acknowledged = true
		result.AcknowledgedSlots++
	}
	result.Published = plan
	return result, nil
}
