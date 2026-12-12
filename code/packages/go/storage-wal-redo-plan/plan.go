// Package storagewalredoplan selects committed WAL page images for redo.
package storagewalredoplan

import (
	"errors"
	"fmt"

	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
)

var (
	ErrTransactionExists   = errors.New("WAL transaction already began in this prefix")
	ErrTransactionInactive = errors.New("WAL transaction is not active")
	ErrRecordKind          = errors.New("WAL record kind is unknown")
	ErrImageWidth          = errors.New("WAL page image has the wrong width")
)

// RedoWrite pairs one committed page image with the commit that selected it.
type RedoWrite struct {
	Record    storagewalrecord.Record
	CommitLSN uint64
}

// RecordError identifies the zero-based input record that refused admission.
// Cause preserves the existing planner's exact refusal identity.
type RecordError struct {
	Index int
	Cause error
}

func (err RecordError) Error() string { return fmt.Sprintf("WAL record %d: %v", err.Index, err.Cause) }
func (err RecordError) Unwrap() error { return err.Cause }

type transaction struct {
	active bool
	writes []storagewalrecord.Record
}

// Plan returns page-image records belonging to committed transactions. The
// supplied record sequence is already admitted, contiguous and stable.
func Plan(layout storagepagelayout.Layout, records []storagewalrecord.Record) ([]RedoWrite, error) {
	plan, err, _ := replayPlan(layout, records)
	return plan, err
}

// PlanWithPosition returns the same redo plan as Plan, but adds the physical
// input position to a record refusal. Layout refusals remain unwrapped.
func PlanWithPosition(layout storagepagelayout.Layout, records []storagewalrecord.Record) ([]RedoWrite, error) {
	plan, err, index := replayPlan(layout, records)
	if err != nil && index >= 0 {
		return nil, RecordError{Index: index, Cause: err}
	}
	return plan, err
}

// replayPlan is the sole ordered transaction planner used by both APIs. It
// reports an input index only for record refusals.
func replayPlan(layout storagepagelayout.Layout, records []storagewalrecord.Record) ([]RedoWrite, error, int) {
	if err := layout.Validate(); err != nil {
		return nil, err, -1
	}

	transactions := make(map[uint64]*transaction)
	var plan []RedoWrite
	for index, record := range records {
		switch record.Kind {
		case storagewalrecord.BeginTransaction:
			if _, exists := transactions[record.TxID]; exists {
				return nil, ErrTransactionExists, index
			}
			transactions[record.TxID] = &transaction{active: true}
		case storagewalrecord.WritePageImage:
			state := transactions[record.TxID]
			if state == nil || !state.active {
				return nil, ErrTransactionInactive, index
			}
			span, err := layout.Span(record.PageID)
			if err != nil {
				return nil, err, index
			}
			if len(record.Image) != int(span.BytesPerPage) {
				return nil, ErrImageWidth, index
			}
			state.writes = append(state.writes, record)
		case storagewalrecord.CommitTransaction:
			state := transactions[record.TxID]
			if state == nil || !state.active {
				return nil, ErrTransactionInactive, index
			}
			state.active = false
			for _, write := range state.writes {
				owned := write
				owned.Image = append([]byte(nil), write.Image...)
				plan = append(plan, RedoWrite{Record: owned, CommitLSN: record.LSN})
			}
			state.writes = nil
		default:
			return nil, ErrRecordKind, index
		}
	}

	return plan, nil, -1
}
