// Package storagewalwitnessentry decodes legacy WAL records and opt-in witnesses.
package storagewalwitnessentry

import (
	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalwitnesspage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-page"
)

// Entry is exactly one legacy WAL record or one commit witness.
type Entry struct {
	Record  storagewalrecord.Record
	Witness storagewalcommitwitness.Witness
}

// DecodePage dispatches one persisted page to its legacy or witness decoder.
func DecodePage(page []byte) (Entry, bool, error) {
	record, present, err := storagewalpageslot.DecodePage(page)
	if err == nil {
		if !present {
			return Entry{}, false, nil
		}
		return Entry{Record: record}, true, nil
	}
	if err != storagewalrecord.ErrKind || page[16] != 4 {
		return Entry{}, false, err
	}
	witness, present, witnessErr := storagewalwitnesspage.DecodePage(page)
	return Entry{Witness: witness}, present, witnessErr
}
