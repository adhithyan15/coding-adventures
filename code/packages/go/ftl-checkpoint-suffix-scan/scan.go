// Package ftlcheckpointsuffixscan reads the append-only log after a selected checkpoint.
package ftlcheckpointsuffixscan

import (
	"errors"

	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlmetadataappendprefix "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-append-prefix"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
)

// Result contains the replay cursor and records accepted after the checkpoint.
type Result struct {
	Cursor   ftlmetadatareplayorder.Cursor
	Accepted []ftlmetadatarecordslot.Observation
	Next     ftlmetadatacheckpointlayout.Slot
	HasNext  bool
}

// ErrNilReader reports that no physical page reader was supplied.
var ErrNilReader = errors.New("checkpoint suffix scan: nil page reader")

// Scan reads the selected bank's suffix in reserved physical order. The
// callback may reuse its page buffer after returning; Inspect detaches decoded
// record fields before the next callback.
func Scan(plan ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, frameBytes int64, initial ftlmetadatareplayorder.Cursor, read ftlcheckpointbankreader.ReadPage) (Result, error) {
	capacity, err := plan.SuffixCapacity(bank, frameBytes)
	if err != nil {
		return Result{}, err
	}
	reservation, err := plan.Reserve(bank, frameBytes, capacity)
	if err != nil {
		return Result{}, err
	}
	if read == nil {
		return Result{}, ErrNilReader
	}
	result := Result{Cursor: initial}
	if len(reservation.Suffix) == 0 {
		return result, nil
	}
	progress := ftlmetadataappendprefix.Progress{Cursor: initial}
	for _, coordinate := range reservation.Suffix {
		page, readErr := read(coordinate)
		if readErr != nil {
			return Result{}, readErr
		}
		observation, inspectErr := ftlmetadatarecordslot.Inspect(page)
		if inspectErr != nil {
			return Result{}, inspectErr
		}
		next, outcome, admitErr := ftlmetadataappendprefix.Admit(progress, observation)
		if admitErr != nil {
			return Result{}, admitErr
		}
		progress = next
		switch outcome {
		case ftlmetadataappendprefix.FirstErased:
			result.Next = coordinate
			result.HasNext = true
		case ftlmetadataappendprefix.Accepted:
			result.Accepted = append(result.Accepted, observation)
		case ftlmetadataappendprefix.Duplicate, ftlmetadataappendprefix.ErasedTail, ftlmetadataappendprefix.Spent:
			// Exact retries consume a physical slot without adding replay state.
		default:
			return Result{}, ftlmetadataappendprefix.ErrSlotState
		}
	}
	result.Cursor = progress.Cursor
	return result, nil
}
