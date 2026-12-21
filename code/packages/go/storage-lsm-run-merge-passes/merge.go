// Package storagelsmrunmergepasses composes every contiguous bounded pass of
// an immutable ordered-run merge without publishing database metadata.
package storagelsmrunmergepasses

import (
	"errors"
	"math"
	"slices"

	batch "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-batch"
	schedule "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-batch-schedule"
	runstore "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-store"
)

var (
	ErrNilStore        = errors.New("LSM merge passes: nil store")
	ErrInvalidLimits   = errors.New("LSM merge passes: invalid limits")
	ErrInvalidID       = errors.New("LSM merge passes: zero or duplicate original run ID")
	ErrBatchBudget     = errors.New("LSM merge passes: scheduled batch count exceeds budget")
	ErrEntryBudget     = errors.New("LSM merge passes: aggregate entry budget exceeded")
	ErrOutputBudget    = errors.New("LSM merge passes: aggregate output byte budget exceeded")
	ErrTemporaryRuns   = errors.New("LSM merge passes: live temporary run budget exceeded")
	ErrTemporaryBytes  = errors.New("LSM merge passes: live temporary byte budget exceeded")
	ErrCounterOverflow = errors.New("LSM merge passes: aggregate counter overflow")
)

// Limits separate cumulative merge work from concurrent temporary space.
// Entry and output-byte budgets are checked after each batch seals. Live bytes
// reserve Store.MaxRunBytes before each output Begin.
type Limits struct {
	FanIn                 uint64
	MaxRetainedHeadBytes  uint64
	MaxBatches            uint64
	MaxEntries            uint64
	MaxOutputBytes        uint64
	MaxTemporaryRuns      uint64
	MaxLiveTemporaryRuns  uint64
	MaxLiveTemporaryBytes uint64
}

// CleanupFailure records one exact-ID removal refusal.
type CleanupFailure struct {
	Kind batch.CleanupKind
	ID   runstore.ID
	Err  error
}

// BatchRecord preserves one batch's detached receipt and ordered inputs.
type BatchRecord struct {
	PassIndex  uint64
	BatchIndex uint64
	InputIDs   []runstore.ID
	Receipt    batch.Receipt
}

// Result is an execution receipt. A singleton returns its borrowed original ID
// with FinalVerified false. RetryIDs are known-owned outputs left after a
// failed removal. Unresolved IDs came from uncertain creates and grant no
// removal authority.
type Result struct {
	OriginalIDs    []runstore.ID
	FinalID        runstore.ID
	FinalVerified  bool
	BatchCount     uint64
	Entries        uint64
	OutputBytes    uint64
	OutputAttempts uint64
	Batches        []BatchRecord
	Cleanup        []CleanupFailure
	RetryIDs       []runstore.ID
	Unresolved     []runstore.Attempt
}

type ownedRun struct{ bytes uint64 }

// Execute composes the complete stable schedule. It validates caller IDs and
// preflights the exact number of scheduled batches against both this call's
// budget and Store's remaining Begin quota before allocating pass outputs or
// invoking a backend. Only sealed outputs created during this call are owned.
func Execute(store *runstore.Store, originalIDs []runstore.ID, limits Limits) (Result, error) {
	if store == nil {
		return Result{}, ErrNilStore
	}
	if err := validateLimits(limits); err != nil || limits.FanIn > uint64(maxInt()) {
		return Result{}, ErrInvalidLimits
	}
	issued := store.Attempts()
	for _, id := range originalIDs {
		if id == 0 || uint64(id) > issued {
			return Result{}, ErrInvalidID
		}
	}
	if len(originalIDs) < 2 {
		ids := append([]runstore.ID(nil), originalIDs...)
		result := Result{OriginalIDs: ids}
		if len(ids) == 1 {
			result.FinalID = ids[0]
		}
		return result, nil
	}
	// validateLimits proved FanIn >= 2; Compose has no remaining refusal case.
	plan, _ := schedule.Compose(uint64(len(originalIDs)), limits.FanIn)
	batchCount := scheduledBatchCount(plan)
	if batchCount > limits.MaxBatches || batchCount > limits.MaxTemporaryRuns || batchCount > store.RemainingAttempts() {
		return Result{}, ErrBatchBudget
	}
	// Schedule and Store quota checks precede proportional input copies.
	ids := append([]runstore.ID(nil), originalIDs...)
	seen := make(map[runstore.ID]struct{}, len(ids))
	for _, id := range ids {
		if _, exists := seen[id]; exists {
			return Result{}, ErrInvalidID
		}
		seen[id] = struct{}{}
	}
	result := Result{OriginalIDs: ids, BatchCount: batchCount}

	owned := make(map[runstore.ID]ownedRun)
	var liveTemporaryBytes uint64
	triedRemove := make(map[runstore.ID]struct{})
	failedRemove := make(map[runstore.ID]struct{})
	cleanupOwned := func() {
		for _, id := range sortedOwnedIDs(owned) {
			if _, tried := triedRemove[id]; tried {
				continue
			}
			triedRemove[id] = struct{}{}
			if removeErr := store.Remove(id); removeErr != nil {
				failedRemove[id] = struct{}{}
				result.Cleanup = append(result.Cleanup, CleanupFailure{Kind: batch.CleanupRemoveOutput, ID: id, Err: removeErr})
			}
		}
	}
	fail := func(primary error) (Result, error) {
		cleanupOwned()
		result.RetryIDs = sortedIDs(failedRemove)
		return result, primary
	}

	current := ids
	for passIndex := uint64(0); passIndex < plan.PassCount(); passIndex++ {
		pass, _ := plan.PassAt(passIndex)
		outputs := make([]runstore.ID, 0, int(pass.OutputCount()))
		for batchIndex := uint64(0); batchIndex < pass.OutputCount(); batchIndex++ {
			span, _ := pass.Batch(batchIndex)
			group := append([]runstore.ID(nil), current[int(span.Start):int(span.End)]...)
			if uint64(len(owned)) >= limits.MaxLiveTemporaryRuns {
				return fail(ErrTemporaryRuns)
			}
			maxRun := store.MaxRunBytes()
			if liveTemporaryBytes > limits.MaxLiveTemporaryBytes || maxRun > limits.MaxLiveTemporaryBytes-liveTemporaryBytes {
				return fail(ErrTemporaryBytes)
			}
			receipt, batchErr := batch.Execute(store, group, batch.Limits{
				MaxFanIn: int(limits.FanIn), MaxRetainedHeadBytes: limits.MaxRetainedHeadBytes,
			})
			result.Batches = append(result.Batches, BatchRecord{PassIndex: passIndex, BatchIndex: batchIndex,
				InputIDs: append([]runstore.ID(nil), group...), Receipt: receipt})
			if receipt.OutputAttempt.ID != 0 {
				result.OutputAttempts++
			}
			for _, item := range receipt.Cleanup {
				result.Cleanup = append(result.Cleanup, CleanupFailure{Kind: item.Kind, ID: item.ID, Err: item.Err})
				if item.Kind == batch.CleanupRemoveOutput {
					failedRemove[item.ID] = struct{}{}
					triedRemove[item.ID] = struct{}{}
				}
			}
			if batchErr != nil {
				if receipt.OutputAttempt.ID != 0 && receipt.OutputAttempt.Outcome != runstore.CreateCreated && receipt.OutputAttempt.Outcome != runstore.CreateNoEffect {
					result.Unresolved = append(result.Unresolved, receipt.OutputAttempt)
				}
				return fail(batchErr)
			}
			if receipt.Phase != batch.PhaseOutputSealed || !receipt.OutputRun.Sealed {
				return fail(runstore.ErrRunUnsealed)
			}
			// Batch's sealed receipt ties this exact ID to its CreateCreated attempt.
			outputID := receipt.OutputRun.ID
			outputBytes := receipt.OutputRun.Run.FileBytes
			nextEntries, nextBytes, countersOK := addCounters(result.Entries, receipt.EntryCount, result.OutputBytes, outputBytes)
			owned[outputID] = ownedRun{bytes: outputBytes}
			if !countersOK {
				return fail(ErrCounterOverflow)
			}
			// The sealed Store receipt is at most MaxRunBytes, which was reserved above.
			nextLiveBytes := liveTemporaryBytes + outputBytes
			if nextEntries > limits.MaxEntries {
				return fail(ErrEntryBudget)
			}
			if nextBytes > limits.MaxOutputBytes {
				return fail(ErrOutputBudget)
			}
			result.Entries, result.OutputBytes = nextEntries, nextBytes
			liveTemporaryBytes = nextLiveBytes
			outputs = append(outputs, outputID)

			// Retire consumed executor-owned inputs only after their replacement
			// is sealed. Original caller IDs are never in owned.
			for _, inputID := range group {
				if _, isOwned := owned[inputID]; !isOwned {
					continue
				}
				if _, tried := triedRemove[inputID]; tried {
					continue
				}
				triedRemove[inputID] = struct{}{}
				if removeErr := store.Remove(inputID); removeErr != nil {
					failedRemove[inputID] = struct{}{}
					result.Cleanup = append(result.Cleanup, CleanupFailure{ID: inputID, Err: removeErr})
				} else {
					liveTemporaryBytes -= owned[inputID].bytes
					delete(owned, inputID)
				}
			}
		}
		current = outputs
	}
	if len(current) != 1 {
		return fail(runstore.ErrBackendContract)
	}
	result.FinalID, result.FinalVerified = current[0], true
	result.RetryIDs = sortedIDs(failedRemove)
	return result, nil
}

func validateLimits(limits Limits) error {
	if limits.FanIn < 2 {
		return ErrInvalidLimits
	}
	return nil
}

// scheduledBatchCount cannot overflow: each successive pass has at most half
// as many outputs as the preceding one, so the total is strictly below twice
// the original input count. Execute bounds that count by maxInt before calling.
func scheduledBatchCount(plan schedule.Schedule) uint64 {
	var total uint64
	for index := uint64(0); index < plan.PassCount(); index++ {
		pass, _ := plan.PassAt(index)
		total += pass.OutputCount()
	}
	return total
}

func addCounters(entries, entryDelta, bytes, byteDelta uint64) (uint64, uint64, bool) {
	nextEntries, entriesOK := add(entries, entryDelta)
	nextBytes, bytesOK := add(bytes, byteDelta)
	return nextEntries, nextBytes, entriesOK && bytesOK
}

func add(left, right uint64) (uint64, bool) {
	if right > math.MaxUint64-left {
		return 0, false
	}
	return left + right, true
}

func sortedOwnedIDs(owned map[runstore.ID]ownedRun) []runstore.ID {
	ids := make([]runstore.ID, 0, len(owned))
	for id := range owned {
		ids = append(ids, id)
	}
	return sortIDs(ids)
}

func sortedIDs(values map[runstore.ID]struct{}) []runstore.ID {
	ids := make([]runstore.ID, 0, len(values))
	for id := range values {
		ids = append(ids, id)
	}
	return sortIDs(ids)
}

func sortIDs(ids []runstore.ID) []runstore.ID {
	slices.Sort(ids)
	return ids
}

func maxInt() int { return int(^uint(0) >> 1) }
