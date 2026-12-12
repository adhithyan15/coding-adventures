// Package ftlmetadataappendprefix admits physical records only while an
// append-only checkpoint-bank suffix still has a writable prefix.
package ftlmetadataappendprefix

import (
	"errors"

	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
)

// Progress is the value state of one physical append-prefix scan.
type Progress struct {
	Cursor     ftlmetadatareplayorder.Cursor
	SeenErased bool
}

// Outcome identifies an accepted physical slot transition.
type Outcome uint8

const (
	// FirstErased records the first free slot and closes the writable prefix.
	FirstErased Outcome = iota + 1
	// ErasedTail preserves an already closed prefix across another erased slot.
	ErasedTail
	// Spent accepts a consumed, uncommitted slot while the prefix remains open.
	Spent
	// Accepted records a new committed frame in the mixed replay cursor.
	Accepted
	// Duplicate recognizes an exact retry of the latest committed frame.
	Duplicate
)

var (
	// ErrAppendPosition reports a programmed or committed slot after an erased hole.
	ErrAppendPosition = errors.New("metadata append prefix: programmed slot follows erased slot")
	// ErrSlotState reports a physical observation outside erased, spent, or committed.
	ErrSlotState = errors.New("metadata append prefix: unknown physical slot state")
)

// Admit applies one detached physical observation to the append prefix. Every
// refusal returns the exact prior value and a zero outcome.
func Admit(before Progress, slot ftlmetadatarecordslot.Observation) (Progress, Outcome, error) {
	return admitPhysical(before, slot.State, func(cursor ftlmetadatareplayorder.Cursor) (ftlmetadatareplayorder.Cursor, ftlmetadatareplayorder.Outcome, error) {
		return ftlmetadatareplayorder.Admit(cursor, slot)
	})
}

// AdmitValidatedFrame applies a classified physical slot and an exact canonical
// frame. The caller owns family validity and committed provenance. Frame bytes
// are ignored for erased and spent states. For committed slots, physical-prefix
// refusals precede replay-rank validation and lower replay errors are unchanged.
func AdmitValidatedFrame(
	before Progress,
	state ftlmappingrecordpage.SlotState,
	frame [52]byte,
) (Progress, Outcome, error) {
	return admitPhysical(before, state, func(cursor ftlmetadatareplayorder.Cursor) (ftlmetadatareplayorder.Cursor, ftlmetadatareplayorder.Outcome, error) {
		return ftlmetadatareplayorder.AdmitValidatedFrame(cursor, frame)
	})
}

func admitPhysical(
	before Progress,
	state ftlmappingrecordpage.SlotState,
	admitCommitted func(ftlmetadatareplayorder.Cursor) (ftlmetadatareplayorder.Cursor, ftlmetadatareplayorder.Outcome, error),
) (Progress, Outcome, error) {
	switch state {
	case ftlmappingrecordpage.Erased:
		if before.SeenErased {
			return before, ErasedTail, nil
		}
		after := before
		after.SeenErased = true
		return after, FirstErased, nil
	case ftlmappingrecordpage.Spent:
		if before.SeenErased {
			return before, 0, ErrAppendPosition
		}
		return before, Spent, nil
	case ftlmappingrecordpage.Committed:
		if before.SeenErased {
			return before, 0, ErrAppendPosition
		}
		next, replayOutcome, err := admitCommitted(before.Cursor)
		if err != nil {
			return before, 0, err
		}
		after := before
		after.Cursor = next
		if replayOutcome.Kind == ftlmetadatareplayorder.Accepted {
			return after, Accepted, nil
		}
		if replayOutcome.Kind == ftlmetadatareplayorder.Duplicate {
			return after, Duplicate, nil
		}
		return before, 0, ErrSlotState
	default:
		return before, 0, ErrSlotState
	}
}
