// Package storageleveldbwalcatalog selects the WAL basenames needed by a
// LevelDB 1.23 recovery attempt. It performs no filesystem operations.
package storageleveldbwalcatalog

import (
	"cmp"
	"errors"
	"slices"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
)

// ErrDuplicateLogNumber reports two distinct selected basenames that identify
// the same positive WAL number.
var ErrDuplicateLogNumber = errors.New("LevelDB WAL catalog: duplicate selected log number")

// Log is one exact basename selected from a directory listing.
type Log struct {
	Number uint64
	Name   string
}

// Select returns the positive WAL files needed by a manifest with the given
// log counters. The previous log is included even when it is below minimum.
// Exact selected basenames are preserved, and the result is sorted by number.
// Invalid names and non-log files are ignored. A selected number with two
// distinct spellings is ambiguous and returns nil with ErrDuplicateLogNumber.
func Select(names []string, minimum uint64, previous uint64) ([]Log, error) {
	byNumber := make(map[uint64]string)

	for _, name := range names {
		file, err := storageleveldbfilename.Parse(name)
		if err != nil || file.Kind != storageleveldbfilename.Log || file.Number == 0 {
			continue
		}
		if file.Number < minimum && file.Number != previous {
			continue
		}

		if existing, found := byNumber[file.Number]; found {
			if existing != name {
				return nil, ErrDuplicateLogNumber
			}
			continue
		}
		byNumber[file.Number] = name
	}

	if len(byNumber) == 0 {
		return nil, nil
	}

	logs := make([]Log, 0, len(byNumber))
	for number, name := range byNumber {
		logs = append(logs, Log{Number: number, Name: name})
	}
	slices.SortFunc(logs, func(left, right Log) int {
		return cmp.Compare(left.Number, right.Number)
	})
	return logs, nil
}
