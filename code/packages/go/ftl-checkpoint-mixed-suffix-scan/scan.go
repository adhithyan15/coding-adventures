// Package ftlcheckpointmixedsuffixscan reads one selected bank's mixed-family
// append suffix in its reserved physical order.
package ftlcheckpointmixedsuffixscan

import (
	"errors"

	ftlcheckpointsuffixrecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-suffix-record-slot"
	ftlmetadataappendprefix "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-append-prefix"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

// Result contains the mixed replay cursor, newly accepted suffix records, and
// the first erased physical coordinate when one was observed.
type Result struct {
	Cursor   ftlmetadatareplayorder.Cursor
	Accepted []ftlcheckpointsuffixrecordslot.Observation
	Next     ftlmetadatacheckpointlayout.Slot
	HasNext  bool
}

// ErrNilReader reports that no physical page reader was supplied.
var ErrNilReader = errors.New("checkpoint mixed suffix scan: nil page reader")

// Scan reads the selected bank suffix in physical order. The reader may reuse
// its page buffer after returning; the slot observer detaches frame and record
// values before the next call.
func Scan(
	plan ftlmetadatacheckpointlayout.Layout,
	bank ftlmetadatacheckpointlayout.Bank,
	frameBytes int64,
	initial ftlmetadatareplayorder.Cursor,
	read func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error),
) (Result, error) {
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
	progress := ftlmetadataappendprefix.Progress{Cursor: initial}
	result := Result{}
	for _, coordinate := range reservation.Suffix {
		page, readErr := read(coordinate)
		if readErr != nil {
			return Result{}, readErr
		}
		observation, inspectErr := ftlcheckpointsuffixrecordslot.Inspect(page)
		if inspectErr != nil {
			return Result{}, inspectErr
		}
		next, outcome, admitErr := ftlmetadataappendprefix.AdmitValidatedFrame(progress, observation.State, observation.Frame)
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
			// These states add no newly accepted record.
		default:
			return Result{}, ftlmetadataappendprefix.ErrSlotState
		}
	}
	result.Cursor = progress.Cursor
	return result, nil
}
