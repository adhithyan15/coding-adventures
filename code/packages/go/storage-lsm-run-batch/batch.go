// Package storagelsmrunbatch merges one bounded, ordered batch of immutable
// runs into a newly sealed run. It does not schedule further passes or remove
// any input run.
package storagelsmrunbatch

import (
	"errors"

	merge "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-entry-source-merge"
	runstore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-store"
)

var (
	ErrNilStore      = errors.New("LSM run batch: nil store")
	ErrInvalidLimits = errors.New("LSM run batch: invalid limits")
	ErrEmptyBatch    = errors.New("LSM run batch: batch has no input runs")
	ErrBatchTooWide  = errors.New("LSM run batch: input count exceeds fan-in")
	ErrInvalidID     = errors.New("LSM run batch: zero or duplicate input identifier")
	ErrUnverifiedEOF = errors.New("LSM run batch: source did not verify clean EOF")
)

// Limits bound the source fan-in and detached merge heads. The output run's
// encoded bytes and entries remain bounded by the RunStore's own limits.
type Limits struct {
	MaxFanIn             int
	MaxRetainedHeadBytes uint64
}

type Phase uint8

const (
	// PhaseNoOutputAttempt means input admission failed before Store.Begin.
	PhaseNoOutputAttempt Phase = iota
	// PhaseBeginRefused means Begin was called but issued no output ID.
	PhaseBeginRefused
	// PhaseOutputAttempted means Begin issued an ID, regardless of create outcome.
	PhaseOutputAttempted
	// PhaseOutputSealed means Finish acknowledged a sealed output run.
	PhaseOutputSealed
)

type CleanupKind uint8

const (
	CleanupReaderClose CleanupKind = iota + 1
	CleanupWriterClose
	CleanupRemoveOutput
)

// CleanupFailure records one attempted cleanup refusal. CleanupRemoveOutput is
// present only when an authorized exact-ID Remove was called and failed. The
// batch returns the original operation error separately and never replaces it.
type CleanupFailure struct {
	Kind CleanupKind
	ID   runstore.ID
	Err  error
}

// Receipt describes exactly one scheduler batch. InputIDs is detached. A
// Created output may remain known-owned and unsealed after failure; callers can
// retry exact-ID cleanup using OutputAttempt.ID. No input ID is removed here.
type Receipt struct {
	Phase         Phase
	InputIDs      []runstore.ID
	OutputAttempt runstore.Attempt
	OutputRun     runstore.RunReceipt
	EntryCount    uint64
	Cleanup       []CleanupFailure
}

// Execute processes one nonempty, caller-ordered batch. InputIDs must be one
// contiguous group from the stable multi-pass schedule. The caller serializes
// access to store and must not mutate inputIDs during the call. Sources are
// opened and primed before output creation. Inputs are never modified or
// removed. A zero-entry source group still produces a sealed empty run.
//
// On failure, still-open readers are asked to close in input order; readers
// that reached verified EOF may already have closed during cursor advancement.
// An acquired output is aborted
// without a footer and removed only when Begin established CreateCreated
// ownership. CreateNoEffect consumes an ID but causes no unlink; CreateUnknown
// never authorizes unlink. Cleanup failures are reported in Receipt.Cleanup
// while the first operation error remains the returned error.
func Execute(store *runstore.Store, inputIDs []runstore.ID, limits Limits) (Receipt, error) {
	if err := validate(store, inputIDs, limits); err != nil {
		return Receipt{}, err
	}
	ids := append([]runstore.ID(nil), inputIDs...)
	receipt := Receipt{Phase: PhaseNoOutputAttempt, InputIDs: ids}

	readers := make([]*runstore.RunReader, 0, len(ids))
	sources := make([]merge.EntrySource, 0, len(ids))
	closeReaders := func() {
		for index, reader := range readers {
			if err := reader.Close(); err != nil {
				receipt.Cleanup = append(receipt.Cleanup, CleanupFailure{
					Kind: CleanupReaderClose, ID: ids[index], Err: err,
				})
			}
		}
	}
	failBeforeOutput := func(primary error) (Receipt, error) {
		closeReaders()
		return receipt, primary
	}

	for _, id := range ids {
		reader, openReceipt, err := store.OpenWithReceipt(id)
		if err != nil {
			if openReceipt.CloseAttempted && openReceipt.CloseError != nil {
				receipt.Cleanup = append(receipt.Cleanup, CleanupFailure{
					Kind: CleanupReaderClose, ID: openReceipt.ID, Err: openReceipt.CloseError,
				})
			}
			return failBeforeOutput(err)
		}
		readers = append(readers, reader)
		sources = append(sources, reader)
	}
	cursor, err := merge.NewCursor(sources, merge.Limits{
		MaxFanIn: limits.MaxFanIn, MaxRetainedHeadBytes: limits.MaxRetainedHeadBytes,
	})
	if err != nil {
		return failBeforeOutput(err)
	}

	writer, attempt, beginErr := store.Begin()
	receipt.OutputAttempt = attempt
	if beginErr != nil {
		if attempt.ID == 0 {
			receipt.Phase = PhaseBeginRefused
			closeReaders()
			return receipt, beginErr
		}
		receipt.Phase = PhaseOutputAttempted
		if attempt.CleanupError != nil {
			receipt.Cleanup = append(receipt.Cleanup, CleanupFailure{
				Kind: CleanupWriterClose, ID: attempt.ID, Err: attempt.CleanupError,
			})
		}
		closeReaders()
		cleanupCreated(store, attempt, &receipt)
		return receipt, beginErr
	}
	receipt.Phase = PhaseOutputAttempted

	for {
		entry, more, nextErr := cursor.Next()
		if nextErr != nil {
			closeReaders()
			cleanupWriter(store, writer, attempt, &receipt)
			return receipt, nextErr
		}
		if !more {
			break
		}
		if appendErr := writer.Append(entry); appendErr != nil {
			closeReaders()
			cleanupWriter(store, writer, attempt, &receipt)
			return receipt, appendErr
		}
		receipt.EntryCount++
	}
	for _, reader := range readers {
		if _, ok := reader.Verified(); !ok {
			closeReaders()
			cleanupWriter(store, writer, attempt, &receipt)
			return receipt, ErrUnverifiedEOF
		}
	}

	runReceipt, finishErr := writer.Finish()
	receipt.OutputRun = runReceipt
	if finishErr != nil {
		if runReceipt.CleanupError != nil {
			receipt.Cleanup = append(receipt.Cleanup, CleanupFailure{
				Kind: CleanupWriterClose, ID: attempt.ID, Err: runReceipt.CleanupError,
			})
		}
		cleanupCreated(store, attempt, &receipt)
		return receipt, finishErr
	}
	if !runReceipt.Sealed {
		cleanupCreated(store, attempt, &receipt)
		return receipt, runstore.ErrRunUnsealed
	}
	receipt.Phase = PhaseOutputSealed
	return receipt, nil
}

func validate(store *runstore.Store, ids []runstore.ID, limits Limits) error {
	if store == nil {
		return ErrNilStore
	}
	if limits.MaxFanIn < 1 {
		return ErrInvalidLimits
	}
	if len(ids) == 0 {
		return ErrEmptyBatch
	}
	if len(ids) > limits.MaxFanIn {
		return ErrBatchTooWide
	}
	seen := make(map[runstore.ID]struct{}, len(ids))
	for _, id := range ids {
		if id == 0 {
			return ErrInvalidID
		}
		if _, exists := seen[id]; exists {
			return ErrInvalidID
		}
		seen[id] = struct{}{}
	}
	return nil
}

func cleanupWriter(store *runstore.Store, writer *runstore.Writer, attempt runstore.Attempt, receipt *Receipt) {
	if writer != nil {
		_ = writer.Abort()
		if err := writer.CleanupError(); err != nil {
			receipt.Cleanup = append(receipt.Cleanup, CleanupFailure{Kind: CleanupWriterClose, ID: attempt.ID, Err: err})
		}
	}
	cleanupCreated(store, attempt, receipt)
}

func cleanupCreated(store *runstore.Store, attempt runstore.Attempt, receipt *Receipt) {
	if attempt.Outcome != runstore.CreateCreated || attempt.ID == 0 {
		return
	}
	if err := store.Remove(attempt.ID); err != nil {
		receipt.Cleanup = append(receipt.Cleanup, CleanupFailure{Kind: CleanupRemoveOutput, ID: attempt.ID, Err: err})
	}
}

var _ merge.EntrySource = (*runstore.RunReader)(nil)
