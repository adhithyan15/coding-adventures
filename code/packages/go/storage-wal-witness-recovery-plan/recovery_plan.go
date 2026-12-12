// Package storagewalwitnessrecoveryplan admits redo records from a strict mixed
// WAL scan, with one narrowly recognized damaged-commit witness case.
package storagewalwitnessrecoveryplan

import (
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append"
	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalredoplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-plan"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
	storagewalwitnessentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-entry"
	storagewalwitnessscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-scan"
)

// Plan contains all ordinary records admitted for redo. Reconstructed is set
// only when one damaged Commit page is justified by its immediate witness.
type Plan struct {
	Records       []storagewalrecord.Record
	LastLSN       uint64
	Reconstructed storagewalrecord.Record
}

// Admit scans the entire captured reservation before planning any data effects.
// A synthesis candidate is considered only for the exact strict occupied-after-
// tail refusal and never modifies the caller's page slices or bytes.
func Admit(data storagepagelayout.Layout, pages [][]byte) (Plan, error) {
	scanned, err := storagewalwitnessscan.ScanPages(pages)
	if err == nil {
		if scanned.Tail == storagewalscan.Damaged {
			return Plan{}, &storagewalappend.DamagedTailError{Page: scanned.TailPage, Cause: scanned.Cause}
		}
		records := ordinaryRecords(scanned.Entries)
		if _, err := storagewalredoplan.Plan(data, records); err != nil {
			return Plan{}, err
		}
		return Plan{Records: records, LastLSN: lastEntryLSN(scanned.Entries)}, nil
	}
	if err != storagewalscan.ErrPageAfterTail {
		return Plan{}, err
	}
	return reconstructOneCommit(data, pages, err)
}

func reconstructOneCommit(data storagepagelayout.Layout, pages [][]byte, strictErr error) (Plan, error) {
	var prefixEntries []storagewalwitnessentry.Entry
	damagedPage := -1
	for index, page := range pages {
		entry, present, err := storagewalwitnessentry.DecodePage(page)
		if err != nil || !present {
			damagedPage = index
			break
		}
		prefixEntries = append(prefixEntries, entry)
	}
	if damagedPage <= 0 || damagedPage+1 >= len(pages) || !hasNonzero(pages[damagedPage]) {
		return Plan{}, strictErr
	}

	witnessEntry, present, err := storagewalwitnessentry.DecodePage(pages[damagedPage+1])
	if err != nil || !present || witnessEntry.Witness == (storagewalcommitwitness.Witness{}) {
		return Plan{}, strictErr
	}
	witness := witnessEntry.Witness
	damagedLSN := uint64(damagedPage + 1)
	if witness.LSN != damagedLSN+1 || witness.CommitLSN != damagedLSN {
		return Plan{}, strictErr
	}

	preceding := ordinaryRecords(prefixEntries)
	if _, err := storagewalredoplan.Plan(data, preceding); err != nil {
		return Plan{}, strictErr
	}
	active := activeTransactions(preceding)
	if len(active) != 1 {
		return Plan{}, strictErr
	}
	if _, ok := active[witness.TxID]; !ok {
		return Plan{}, strictErr
	}

	reconstructed := storagewalrecord.Record{
		Kind: storagewalrecord.CommitTransaction,
		LSN:  damagedLSN,
		TxID: witness.TxID,
	}
	page, err := storagewalpageslot.EncodePage(int64(len(pages[damagedPage])), reconstructed)
	if err != nil {
		return Plan{}, strictErr
	}
	substituted := make([][]byte, len(pages))
	copy(substituted, pages)
	substituted[damagedPage] = page

	completed, err := storagewalwitnessscan.ScanPages(substituted)
	if err != nil || completed.Tail == storagewalscan.Damaged {
		return Plan{}, strictErr
	}
	records := ordinaryRecords(completed.Entries)
	if _, err := storagewalredoplan.Plan(data, records); err != nil {
		return Plan{}, strictErr
	}
	return Plan{
		Records:       records,
		LastLSN:       lastEntryLSN(completed.Entries),
		Reconstructed: reconstructed,
	}, nil
}

func ordinaryRecords(entries []storagewalwitnessentry.Entry) []storagewalrecord.Record {
	var records []storagewalrecord.Record
	for _, entry := range entries {
		if entry.Witness != (storagewalcommitwitness.Witness{}) {
			continue
		}
		records = append(records, entry.Record)
	}
	return records
}

func lastEntryLSN(entries []storagewalwitnessentry.Entry) uint64 {
	if len(entries) == 0 {
		return 0
	}
	last := entries[len(entries)-1]
	if last.Witness != (storagewalcommitwitness.Witness{}) {
		return last.Witness.LSN
	}
	return last.Record.LSN
}

func activeTransactions(records []storagewalrecord.Record) map[uint64]struct{} {
	active := make(map[uint64]struct{})
	for _, record := range records {
		switch record.Kind {
		case storagewalrecord.BeginTransaction:
			active[record.TxID] = struct{}{}
		case storagewalrecord.CommitTransaction:
			delete(active, record.TxID)
		}
	}
	return active
}

func hasNonzero(page []byte) bool {
	for _, value := range page {
		if value != 0 {
			return true
		}
	}
	return false
}
