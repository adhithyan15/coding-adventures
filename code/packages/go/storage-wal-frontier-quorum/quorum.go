// Package storagewalfrontierquorum selects a frontier supported by two of three copies.
package storagewalfrontierquorum

import (
	"errors"

	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

const maxPortable uint64 = 9_007_199_254_740_991

var (
	ErrEpoch         = errors.New("requested WAL frontier epoch is invalid")
	ErrEpochMismatch = errors.New("WAL frontier copy belongs to another epoch")
	ErrNoQuorum      = errors.New("WAL frontier copies have no exact two-copy quorum")
	ErrConflict      = errors.New("WAL frontier minority is not an adjacent monotone record")
)

// Selection is the exact record selected by the copy quorum and its positional vote mask.
type Selection struct {
	Record   storagewalfrontierrecord.Record
	Matching [3]bool
}

// Select returns the exact two-or-more-copy quorum for epoch. Malformed frames
// are nonvoting; a valid frame from another epoch refuses the selection.
func Select(epoch uint64, frames [3][]byte) (Selection, error) {
	if epoch == 0 || epoch > maxPortable {
		return Selection{}, ErrEpoch
	}

	var records [3]storagewalfrontierrecord.Record
	var valid [3]bool
	for i, frame := range frames {
		record, err := storagewalfrontierrecord.Decode(frame)
		if err != nil {
			continue
		}
		if record.Epoch != epoch {
			return Selection{}, ErrEpochMismatch
		}
		records[i] = record
		valid[i] = true
	}

	var selected storagewalfrontierrecord.Record
	found := false
	for i := 0; i < len(records); i++ {
		if !valid[i] {
			continue
		}
		votes := 0
		for j := 0; j < len(records); j++ {
			if valid[j] && records[j] == records[i] {
				votes++
			}
		}
		if votes >= 2 {
			selected = records[i]
			found = true
			break
		}
	}
	if !found {
		return Selection{}, ErrNoQuorum
	}

	result := Selection{Record: selected}
	for i := range records {
		if valid[i] && records[i] == selected {
			result.Matching[i] = true
		} else if valid[i] && !adjacentMonotone(selected, records[i]) {
			return Selection{}, ErrConflict
		}
	}
	return result, nil
}

func adjacentMonotone(quorum, minority storagewalfrontierrecord.Record) bool {
	if minority.Generation < quorum.Generation {
		return quorum.Generation-minority.Generation == 1 && minority.LastCommitLSN < quorum.LastCommitLSN
	}
	if minority.Generation > quorum.Generation {
		return minority.Generation-quorum.Generation == 1 && minority.LastCommitLSN > quorum.LastCommitLSN
	}
	return false
}
