// Package storageleveldbwalpoint resolves a snapshot over an ordered set of
// immutable recovered WAL runs.
package storageleveldbwalpoint

import (
	"errors"

	storageleveldbwalcatalogrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog-recovery"
	storagelsmversionedmemtable "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-versioned-memtable"
)

var ErrInvalidLogOrder = errors.New("LevelDB WAL point lookup: log numbers must be positive and strictly increasing")

// Result identifies the record visible at a snapshot and the WAL whose
// same-sequence, same-kind write won. Point.Kind distinguishes a hit at
// sequence zero from a miss. LogNumber is positive for every returned hit.
type Result struct {
	Point     storagelsmversionedmemtable.ReadResult
	LogNumber uint64
}

// Choose returns the winner between two already-detached candidates. Missing
// yields the other candidate; higher sequence wins, then a value wins over a
// deletion at equal sequence, then the higher WAL number wins for equal kind.
// On an exact log/kind tie the right candidate is retained deterministically.
// The returned Result shares the selected candidate's detached value bytes and
// does not allocate.
func Choose(left, right Result) Result {
	if left.Point.Kind == storagelsmversionedmemtable.ReadMissing {
		if right.Point.Kind == storagelsmversionedmemtable.ReadMissing {
			return Result{}
		}
		return right
	}
	if right.Point.Kind == storagelsmversionedmemtable.ReadMissing {
		return left
	}
	if right.Point.Sequence > left.Point.Sequence {
		return right
	}
	if right.Point.Sequence < left.Point.Sequence {
		return left
	}
	if winsTie(right.Point.Kind, left.Point.Kind) {
		return right
	}
	if winsTie(left.Point.Kind, right.Point.Kind) {
		return left
	}
	if right.LogNumber >= left.LogNumber {
		return right
	}
	return left
}

// Lookup resolves user at snapshot across runs in increasing WAL number order.
// It borrows the runs and user bytes for the call. Value bytes in a hit are
// detached by FrozenRun.Get. The inputs must remain stable and immutable while
// concurrent calls use them.
func Lookup(runs []storageleveldbwalcatalogrecovery.Run, user []byte, snapshot uint64) (Result, error) {
	for index, run := range runs {
		number := run.Log.Number
		if number == 0 || (index > 0 && number <= runs[index-1].Log.Number) {
			return Result{}, ErrInvalidLogOrder
		}
	}

	if len(runs) == 0 {
		// Even an empty catalog validates the key and snapshot limits.
		if _, err := (storagelsmversionedmemtable.FrozenRun{}).Get(user, snapshot); err != nil {
			return Result{}, err
		}
		return Result{}, nil
	}

	var result Result
	for _, run := range runs {
		point, err := run.File.Run.Get(user, snapshot)
		if err != nil {
			return Result{}, err
		}
		if point.Kind == storagelsmversionedmemtable.ReadMissing {
			continue
		}
		result = Choose(result, Result{Point: point, LogNumber: run.Log.Number})
	}
	return result, nil
}

func winsTie(candidate, selected storagelsmversionedmemtable.ReadKind) bool {
	if candidate == storagelsmversionedmemtable.ReadValue && selected == storagelsmversionedmemtable.ReadDeleted {
		return true
	}
	return false
}
