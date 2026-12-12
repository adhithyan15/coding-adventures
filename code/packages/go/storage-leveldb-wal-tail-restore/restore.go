// Package storageleveldbwaltailrestore truncates and syncs one stable WAL view
// to the append position admitted by checked recovery.
package storageleveldbwaltailrestore

import (
	"errors"
	"io"

	storageleveldbwalfilerecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-file-recovery"
)

var ErrRetainedEntryLimit = errors.New("LevelDB WAL tail restore: retained-entry limit exceeded")

// Device is one exclusive, stable WAL view that can be read, shortened, and
// synced without closing or replacing the underlying file.
type Device interface {
	io.ReaderAt
	Truncate(size int64) error
	Sync() error
}

// Stage records the furthest restoration effect reached or attempted.
type Stage uint8

const (
	// StageNoEffects means recovery refused before any Truncate or Sync attempt.
	// Recovery may have read bytes before refusing.
	StageNoEffects Stage = iota
	// StageTruncateAttempted means Truncate was called and returned an error;
	// its effect is unknown.
	StageTruncateAttempted
	// StageSyncUncertain means Sync was called and returned an error. A prior
	// successful Truncate may have changed the live view but is not yet known
	// durable.
	StageSyncUncertain
	// StageReady means any required shrink and the durability Sync succeeded.
	StageReady
)

// Receipt describes restoration progress. AppendOffset is meaningful after successful recovery, including
// StageTruncateAttempted, StageSyncUncertain, and StageReady. Truncated is true only when this call's Truncate
// returned success; even then, durability is uncertain until Sync succeeds.
type Receipt struct {
	Stage        Stage
	AppendOffset int64
	Truncated    bool
}

// Budget limits decoded WriteBatch operations in this file and the exact
// retained entries admitted from it. MaxRetainedEntries is the remaining
// aggregate allowance supplied by the caller. Both limits are strict, and
// zero admits empty files and batches.
type Budget struct {
	MaxOperationsPerFile uint64
	MaxRetainedEntries   uint64
}

// Restore replays one stable captured file view, truncates it only when the
// admitted append position is smaller than fileSize, then syncs exactly once
// after admitted replay and any needed successful truncate.
// It does not close or replace device. On any error the recovered prefix is
// withheld; errors are returned unchanged. A retry must recapture the current
// size from the same exclusive device before calling Restore again.
func Restore(device Device, fileSize int64, limits storageleveldbwalfilerecovery.Limits) (storageleveldbwalfilerecovery.Recovered, Receipt, error) {
	recovered, appendOffset, err := storageleveldbwalfilerecovery.RecoverForAppend(device, fileSize, limits)
	if err != nil {
		return storageleveldbwalfilerecovery.Recovered{}, Receipt{Stage: StageNoEffects}, err
	}
	return restoreAdmitted(device, fileSize, recovered, appendOffset)
}

// RestoreWithBudget replays and checks the held WAL before any Truncate or
// Sync. Physical, semantic and per-file operation refusals preserve their
// lower error order. The exact Run.Len is checked after clean EOF; if it
// exceeds the remaining aggregate allowance, the result and append offset are
// withheld and the receipt remains StageNoEffects. The device is borrowed and
// is never closed.
func RestoreWithBudget(device Device, fileSize int64, limits storageleveldbwalfilerecovery.Limits, budget Budget) (storageleveldbwalfilerecovery.Recovered, Receipt, error) {
	recovered, appendOffset, err := storageleveldbwalfilerecovery.RecoverForAppendWithEntryLimit(
		device, fileSize, limits, budget.MaxOperationsPerFile,
	)
	if err != nil {
		return storageleveldbwalfilerecovery.Recovered{}, Receipt{Stage: StageNoEffects}, err
	}
	if uint64(recovered.Run.Len()) > budget.MaxRetainedEntries {
		return storageleveldbwalfilerecovery.Recovered{}, Receipt{Stage: StageNoEffects}, ErrRetainedEntryLimit
	}
	return restoreAdmitted(device, fileSize, recovered, appendOffset)
}

func restoreAdmitted(device Device, fileSize int64, recovered storageleveldbwalfilerecovery.Recovered, appendOffset int64) (storageleveldbwalfilerecovery.Recovered, Receipt, error) {
	receipt := Receipt{Stage: StageNoEffects, AppendOffset: appendOffset}
	if appendOffset < fileSize {
		receipt.Stage = StageTruncateAttempted
		if err := device.Truncate(appendOffset); err != nil {
			return storageleveldbwalfilerecovery.Recovered{}, receipt, err
		}
		receipt.Truncated = true
	}

	receipt.Stage = StageSyncUncertain
	if err := device.Sync(); err != nil {
		return storageleveldbwalfilerecovery.Recovered{}, receipt, err
	}
	receipt.Stage = StageReady
	return recovered, receipt, nil
}
