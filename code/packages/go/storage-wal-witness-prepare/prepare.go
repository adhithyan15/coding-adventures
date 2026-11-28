// Package storagewalwitnessprepare plans a transaction in a physically ranked WAL.
package storagewalwitnessprepare

import (
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewaldatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-data-layout"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalwitnessentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-entry"
)

// Plan contains the ordinary records and adjacent witness to append.
type Plan struct {
	Records []storagewalrecord.Record
	Witness storagewalcommitwitness.Witness
}

// Prepare validates a transaction against a physically ranked entry prefix.
func Prepare(
	log, data storagepagelayout.Layout,
	prefix []storagewalwitnessentry.Entry,
	txID uint64,
	images []storagewalpreparecommit.PageImage,
) (Plan, error) {
	if err := storagewaldatalayout.Validate(log, data); err != nil {
		return Plan{}, err
	}

	physicalCount := uint64(len(prefix))
	reservation := uint64(log.PageCount)
	if physicalCount > reservation {
		return Plan{}, storagewalpreparecommit.ErrInsufficientSlots
	}
	remainingSlots := reservation - physicalCount
	if remainingSlots < 3 || uint64(len(images)) > remainingSlots-3 {
		return Plan{}, storagewalpreparecommit.ErrInsufficientSlots
	}

	projected := make([]storagewalrecord.Record, 0, len(prefix))
	var ordinaryLSN uint64 = 1
	for _, entry := range prefix {
		if entry.Witness != (storagewalcommitwitness.Witness{}) {
			continue
		}
		record := entry.Record
		record.LSN = ordinaryLSN
		projected = append(projected, record)
		ordinaryLSN++
	}

	records, err := storagewalpreparecommit.Prepare(log, data, projected, txID, images)
	if err != nil {
		return Plan{}, err
	}

	firstPhysicalLSN := physicalCount + 1
	for index := range records {
		records[index].LSN = firstPhysicalLSN + uint64(index)
	}
	commitLSN := records[len(records)-1].LSN
	witness := storagewalcommitwitness.Witness{
		LSN:       commitLSN + 1,
		TxID:      txID,
		CommitLSN: commitLSN,
	}
	if _, err := storagewalcommitwitness.Encode(witness); err != nil {
		return Plan{}, err
	}
	return Plan{Records: records, Witness: witness}, nil
}
