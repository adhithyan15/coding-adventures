// Package storagewalwitnessscan scans physical WAL pages with optional commit witnesses.
package storagewalwitnessscan

import (
	"errors"

	storagewalcommitwitness "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit-witness"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
	storagewalwitnessentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-witness-entry"
)

// Result is the ordered admitted entry prefix and its first tail position.
type Result struct {
	Entries  []storagewalwitnessentry.Entry
	Tail     storagewalscan.TailKind
	TailPage int64
	Cause    error
}

var ErrWitnessLink = errors.New("WAL commit witness does not match its preceding commit")

// ScanPages validates a fixed-width reservation containing records and witnesses.
func ScanPages(pages [][]byte) (Result, error) {
	if len(pages) == 0 {
		return Result{Tail: storagewalscan.Full, TailPage: 0}, nil
	}

	pageWidth := len(pages[0])
	var entries []storagewalwitnessentry.Entry
	tail := storagewalscan.TailKind(0)
	var tailPage int64
	var cause error
	nextLSN := uint64(1)
	var previous storagewalwitnessentry.Entry

	for index, page := range pages {
		if index > 0 && len(page) != pageWidth {
			return Result{}, storagewalscan.ErrPageWidthMismatch
		}

		entry, present, err := storagewalwitnessentry.DecodePage(page)
		if index == 0 && err == storagewalpageslot.ErrPageSize {
			return Result{}, err
		}
		if tail != 0 {
			if err != nil || present {
				return Result{}, storagewalscan.ErrPageAfterTail
			}
			continue
		}
		if err != nil {
			tail = storagewalscan.Damaged
			tailPage = int64(index)
			cause = err
			continue
		}
		if !present {
			tail = storagewalscan.Vacant
			tailPage = int64(index)
			continue
		}

		lsn := entry.Record.LSN
		if entry.Witness != (storagewalcommitwitness.Witness{}) {
			lsn = entry.Witness.LSN
		}
		if lsn != nextLSN {
			return Result{}, storagewalscan.ErrSequence
		}
		if entry.Witness != (storagewalcommitwitness.Witness{}) {
			if previous.Witness != (storagewalcommitwitness.Witness{}) ||
				previous.Record.Kind != storagewalrecord.CommitTransaction ||
				previous.Record.TxID != entry.Witness.TxID ||
				previous.Record.LSN != entry.Witness.CommitLSN {
				return Result{}, ErrWitnessLink
			}
		}
		entries = append(entries, entry)
		previous = entry
		nextLSN++
	}

	if tail == 0 {
		return Result{Entries: entries, Tail: storagewalscan.Full, TailPage: int64(len(pages))}, nil
	}
	return Result{Entries: entries, Tail: tail, TailPage: tailPage, Cause: cause}, nil
}
