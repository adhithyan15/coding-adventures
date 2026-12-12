// Package storageleveldbwalsealinput composes the immutable WAL runs and
// physical log identities that a later LevelDB flush must seal together.
// It performs no filesystem or table effects.
package storageleveldbwalsealinput

import (
	"errors"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbheldwalwriter "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-wal-writer"
	storageleveldbsequencespan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-sequence-span"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
	storagelsmmergefrozenruns "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-merge-frozen-runs"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

var (
	ErrInvalidLogOrder           = errors.New("LevelDB WAL seal input: invalid physical log order")
	ErrPendingNotNewest          = errors.New("LevelDB WAL seal input: pending log is not newer than recovered logs")
	ErrTooManyRuns               = errors.New("LevelDB WAL seal input: too many immutable runs")
	ErrInvalidLogIdentity        = errors.New("LevelDB WAL seal input: physical log name and number disagree")
	ErrOlderSequenceBeyondCutoff = errors.New("LevelDB WAL seal input: recovered sequence exceeds pending cutoff")
)

// Input is a detached, complete input description for one future flush.
// Runs are ordered to preserve current read precedence on exact internal-key
// ties. RetirementLogs identifies intended future retirement and retains every
// physical WAL identity, including empty logs.
type Input struct {
	Runs           []storagelsmversionedmemtable.FrozenRun
	RetirementLogs []storageleveldbwalcatalog.Log
	LastSequence   uint64
}

// Compose combines the pending writer with all older recovered WAL runs.
// The caller must provide unmodified outputs from FreezeRuns and WAL Recover
// captured under one stable database owner, and serialize database ownership
// while composing. In particular, the recovery summaries must come from the
// same owner as the pending snapshot; this checks their reported high-waters
// but does not attest fabricated run contents. The pending writer's Active run precedes its Recovered run;
// older WAL runs follow in descending log-number order. Empty runs still
// count against the standalone merge cursor's hard run limit. The output
// preserves every input physical log name for later retirement accounting.
// It checks the captured cutoff's LevelDB sequence ceiling and each physical
// basename's parsed kind/number identity. It does not walk run entries to
// reconstruct or revalidate producer metadata. No filesystem effects occur.
func Compose(pending storageleveldbwalcatalog.Log, snapshot storageleveldbheldwalwriter.FrozenRuns, older storageleveldbwalcatalogrecovery.Recovered) (Input, error) {
	if err := validateLog(pending); err != nil {
		return Input{}, err
	}
	if _, err := storageleveldbsequencespan.Admit(snapshot.LastSequence, 0); err != nil {
		return Input{}, err
	}
	for index, run := range older.Runs {
		if err := validateLog(run.Log); err != nil {
			return Input{}, err
		}
		if index > 0 && run.Log.Number <= older.Runs[index-1].Log.Number {
			return Input{}, ErrInvalidLogOrder
		}
		if run.File.HasSequence {
			if _, err := storageleveldbsequencespan.Admit(run.File.LastSequence, 0); err != nil {
				return Input{}, err
			}
			if run.File.LastSequence > snapshot.LastSequence {
				return Input{}, ErrOlderSequenceBeyondCutoff
			}
		}
	}
	if older.HasSequence {
		if _, err := storageleveldbsequencespan.Admit(older.LastSequence, 0); err != nil {
			return Input{}, err
		}
		if older.LastSequence > snapshot.LastSequence {
			return Input{}, ErrOlderSequenceBeyondCutoff
		}
	}
	if len(older.Runs) > 0 && pending.Number <= older.Runs[len(older.Runs)-1].Log.Number {
		return Input{}, ErrPendingNotNewest
	}
	if len(older.Runs)+2 > storagelsmmergefrozenruns.MaxRuns {
		return Input{}, ErrTooManyRuns
	}

	runs := make([]storagelsmversionedmemtable.FrozenRun, 0, len(older.Runs)+2)
	runs = append(runs, snapshot.Active, snapshot.Recovered)
	for index := len(older.Runs) - 1; index >= 0; index-- {
		runs = append(runs, older.Runs[index].File.Run)
	}

	retirementLogs := make([]storageleveldbwalcatalog.Log, 0, len(older.Runs)+1)
	for _, run := range older.Runs {
		retirementLogs = append(retirementLogs, run.Log)
	}
	retirementLogs = append(retirementLogs, pending)
	return Input{Runs: runs, RetirementLogs: retirementLogs, LastSequence: snapshot.LastSequence}, nil
}

func validateLog(log storageleveldbwalcatalog.Log) error {
	parsed, err := storageleveldbfilename.Parse(log.Name)
	if log.Number == 0 || err != nil || parsed.Kind != storageleveldbfilename.Log || parsed.Number != log.Number {
		return ErrInvalidLogIdentity
	}
	return nil
}
