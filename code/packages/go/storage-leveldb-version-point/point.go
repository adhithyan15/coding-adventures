// Package storageleveldbversionpoint applies LevelDB file candidate order to
// one snapshot-aware table point callback.
package storageleveldbversionpoint

import (
	"errors"

	storageleveldbfilerange "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-range"
	storageleveldbfileversion "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-version"
	storageleveldbselection "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-point-file-selection"
	storageleveldbtablepoint "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-table-point"
)

var (
	ErrNilReadTable       = errors.New("LevelDB version point: nil table reader")
	ErrInvalidPointResult = errors.New("LevelDB version point: invalid callback result")
	ErrPointAfterSnapshot = errors.New("LevelDB version point: callback result exceeds snapshot")
)

// ReadTable resolves one selected manifest file. user is borrowed for the
// duration of the callback. The returned point value must be detached.
type ReadTable func(file storageleveldbfilerange.Metadata, user []byte, snapshot uint64) (storageleveldbtablepoint.Result, error)

// Result identifies the first visible point hit. A complete miss has a zero
// Point and file number zero.
type Result struct {
	Point      storageleveldbtablepoint.Result
	FileNumber uint64
}

// Lookup visits selected table files in LevelDB 1.23 order until a value or
// deletion is found. Callback errors and planner refusals are returned
// unchanged with a zero result. No callback is retained after the call.
func Lookup(version storageleveldbfileversion.Version, read ReadTable, user []byte, snapshot uint64) (Result, error) {
	if read == nil {
		return Result{}, ErrNilReadTable
	}
	files, err := storageleveldbselection.Select(version, user, snapshot)
	if err != nil {
		return Result{}, err
	}
	for _, file := range files {
		point, err := read(file, user, snapshot)
		if err != nil {
			return Result{}, err
		}
		if err := validatePoint(point, snapshot); err != nil {
			return Result{}, err
		}
		if point.Kind != storageleveldbtablepoint.Missing {
			return Result{Point: point, FileNumber: file.Number}, nil
		}
	}
	return Result{}, nil
}

func validatePoint(point storageleveldbtablepoint.Result, snapshot uint64) error {
	switch point.Kind {
	case storageleveldbtablepoint.Missing:
		if point.Sequence != 0 || point.Value != nil {
			return ErrInvalidPointResult
		}
	case storageleveldbtablepoint.Value:
		if point.Sequence > snapshot {
			return ErrPointAfterSnapshot
		}
	case storageleveldbtablepoint.Deleted:
		if point.Value != nil {
			return ErrInvalidPointResult
		}
		if point.Sequence > snapshot {
			return ErrPointAfterSnapshot
		}
	default:
		return ErrInvalidPointResult
	}
	return nil
}
