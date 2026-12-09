package storageleveldbreadwrite

import (
	"errors"
	"io/fs"

	storageleveldbdirectoryrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-directory-recovery"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalcoldcleanupplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-cold-cleanup-plan"
	storageleveldbwalretirementexecute "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-retirement-execute"
)

var (
	// ErrWALCleanupUnavailable reports an owner without a retained locked directory.
	ErrWALCleanupUnavailable = errors.New("LevelDB read-write: obsolete WAL cleanup is unavailable")
	// ErrWALCleanupViewChanged reports disk metadata that differs from the owner view.
	ErrWALCleanupViewChanged = errors.New("LevelDB read-write: cleanup discovery differs from the installed manifest view")
	// ErrWALCleanupTargetLive reports a pending cleanup name that is selected or active.
	ErrWALCleanupTargetLive = errors.New("LevelDB read-write: cleanup target is selected or live")
)

// coldWALCleanupPending is one bounded retry authorization. It contains only
// exact obsolete names admitted by one successful discovery, not the complete
// directory listing. Its counters bind the original classification.
type coldWALCleanupPending struct {
	input storageleveldbwalcoldcleanupplan.Input
	logs  []storageleveldbwalcatalog.Log
}

// CleanupObsoleteWALs freshly discovers CURRENT, its manifest, and one
// directory listing under this locked owner. It removes only exact observed
// WAL names classified obsolete by LevelDB's cold-open predicate and then
// syncs the retained directory. It leaves the live and pending writers alone.
//
// An uncertain removal or directory sync retains the exact original target
// set in this DB for a same-owner retry. A retry rediscovers and verifies the
// current manifest, refuses targets that are now selected or live, and never
// adds newly observed names to the earlier authorization. Reopening the DB
// starts with fresh evidence. Ordinary Get and Write calls remain available
// while removal and sync callbacks run; Close waits for the operation. WAL
// rotations may continue because the allocator advances beyond every numeric
// name admitted at Open and cannot make a cleanup target active.
func (db DB) CleanupObsoleteWALs() (storageleveldbwalretirementexecute.Receipt, error) {
	if db.state == nil {
		return storageleveldbwalretirementexecute.Receipt{}, fs.ErrClosed
	}
	state := db.state
	state.mu.Lock()
	if state.closed {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, fs.ErrClosed
	}
	if state.flushPoison != nil {
		err := errors.Join(ErrFlushPoisoned, state.flushPoison)
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, err
	}
	if state.flushDone != nil {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, ErrFlushInProgress
	}
	if state.directoryLease == nil || state.flushRoot == nil || state.rotationDir == nil {
		err := state.rotationErr
		if err == nil {
			err = state.flushUnavailable
		}
		if err == nil {
			err = ErrWALCleanupUnavailable
		}
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, err
	}
	effects, ok := state.rotationDir.(storageleveldbwalretirementexecute.ColdEffects)
	if !ok {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, ErrWALCleanupUnavailable
	}
	manifest := state.older.Manifest
	active := state.wal.ActiveLog
	var pendingLog storageleveldbwalcatalog.Log
	hasPending := state.pending != nil
	if hasPending {
		pendingLog = state.pending.ActiveLog
	}
	limits := state.manifestLimits
	root := state.flushRoot
	prior := state.coldWALCleanup
	done := make(chan struct{})
	state.flushDone = done
	state.mu.Unlock()

	defer func() {
		state.mu.Lock()
		close(done)
		state.flushDone = nil
		state.mu.Unlock()
	}()

	discovery, names, err := storageleveldbdirectoryrecovery.DiscoverWithFileNames(rootDirectory{root: root}, "leveldb.BytewiseComparator", limits)
	if err != nil {
		return storageleveldbwalretirementexecute.Receipt{}, err
	}
	if discovery.Manifest.Pointer.Name != manifest.Pointer.Name || discovery.Manifest.Pointer.Number != manifest.Pointer.Number || !sameManifestSnapshot(discovery.Manifest.Snapshot, manifest.Snapshot) {
		return storageleveldbwalretirementexecute.Receipt{}, ErrWALCleanupViewChanged
	}
	currentInput := storageleveldbwalcoldcleanupplan.Input{
		ObservedNames: names,
		LogNumber:     discovery.Manifest.Snapshot.Counters.LogNumber,
		PrevLogNumber: discovery.Manifest.Snapshot.Counters.PrevLogNumber,
	}
	currentPlan, err := storageleveldbwalcoldcleanupplan.Compose(currentInput)
	if err != nil {
		return storageleveldbwalretirementexecute.Receipt{}, err
	}

	work := prior
	if work == nil {
		if len(currentPlan.Obsolete) == 0 {
			return storageleveldbwalretirementexecute.Receipt{Stage: storageleveldbwalretirementexecute.StageNoEffects}, nil
		}
		work = cleanupPendingFromPlan(currentInput, currentPlan.Obsolete)
	} else if err := validateColdCleanupTargets(work.logs, currentInput.LogNumber, currentInput.PrevLogNumber, active, pendingLog, hasPending); err != nil {
		return storageleveldbwalretirementexecute.Receipt{}, err
	}

	state.mu.Lock()
	if state.closed {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, fs.ErrClosed
	}
	if state.flushPoison != nil {
		err := errors.Join(ErrFlushPoisoned, state.flushPoison)
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, err
	}
	if state.older.Manifest.Pointer.Name != manifest.Pointer.Name || state.older.Manifest.Pointer.Number != manifest.Pointer.Number || !sameManifestSnapshot(state.older.Manifest.Snapshot, manifest.Snapshot) {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, ErrWALCleanupViewChanged
	}
	active = state.wal.ActiveLog
	hasPending = state.pending != nil
	if hasPending {
		pendingLog = state.pending.ActiveLog
	}
	if err := rejectLiveCleanupTargets(work.logs, active, pendingLog, hasPending); err != nil {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, err
	}
	if prior == nil {
		state.coldWALCleanup = work
	} else if state.coldWALCleanup != prior {
		state.mu.Unlock()
		return storageleveldbwalretirementexecute.Receipt{}, ErrFlushInProgress
	}
	state.mu.Unlock()

	receipt, err := storageleveldbwalretirementexecute.ExecuteCold(work.input, effects)
	if err == nil && receipt.Stage == storageleveldbwalretirementexecute.StageDurable {
		state.mu.Lock()
		if state.coldWALCleanup == work {
			state.coldWALCleanup = nil
		}
		state.mu.Unlock()
	}
	return receipt, err
}

func cleanupPendingFromPlan(input storageleveldbwalcoldcleanupplan.Input, logs []storageleveldbwalcatalog.Log) *coldWALCleanupPending {
	names := make([]string, len(logs))
	for index, log := range logs {
		names[index] = log.Name
	}
	return &coldWALCleanupPending{
		input: storageleveldbwalcoldcleanupplan.Input{
			ObservedNames: names,
			LogNumber:     input.LogNumber,
			PrevLogNumber: input.PrevLogNumber,
		},
		logs: append([]storageleveldbwalcatalog.Log(nil), logs...),
	}
}

func validateColdCleanupTargets(logs []storageleveldbwalcatalog.Log, logNumber, prevLogNumber uint64, active, pending storageleveldbwalcatalog.Log, hasPending bool) error {
	if err := rejectLiveCleanupTargets(logs, active, pending, hasPending); err != nil {
		return err
	}
	for _, log := range logs {
		// The number remains protected even if the exact name disappeared
		// after the previous attempt. In particular, zero can become selected
		// when a later manifest sets PrevLogNumber to zero.
		if log.Number >= logNumber || log.Number == prevLogNumber {
			return ErrWALCleanupTargetLive
		}
	}
	return nil
}

func rejectLiveCleanupTargets(logs []storageleveldbwalcatalog.Log, active, pending storageleveldbwalcatalog.Log, hasPending bool) error {
	for _, log := range logs {
		if log.Number == active.Number || (hasPending && log.Number == pending.Number) {
			return ErrWALCleanupTargetLive
		}
	}
	return nil
}
