// Package storagewalfrontierbankselection selects a WAL frontier from two mirror banks.
package storagewalfrontierbankselection

import (
	"errors"

	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
)

const maxPortable uint64 = 9_007_199_254_740_991

var (
	ErrEpoch         = errors.New("requested WAL frontier epoch is invalid")
	ErrEpochMismatch = errors.New("WAL frontier copy belongs to another epoch")
	ErrNoBank        = errors.New("neither WAL frontier bank has two matching copies")
	ErrConflict      = errors.New("WAL frontier copies are not adjacent monotone records")
)

// Selection is the selected bank, its record and the positional exact-copy mask.
type Selection struct {
	Record   storagewalfrontierrecord.Record
	Bank     int
	Matching [4]bool
}

// Select chooses between slots 0/1 and 2/3. Malformed or vacant pages do not
// vote; any valid page from another epoch refuses the entire selection.
func Select(epoch uint64, frames [4][]byte) (Selection, error) {
	if epoch == 0 || epoch > maxPortable {
		return Selection{}, ErrEpoch
	}

	var records [4]storagewalfrontierrecord.Record
	var valid [4]bool
	for index, frame := range frames {
		record, err := storagewalfrontierrecord.Decode(frame)
		if err != nil {
			continue
		}
		if record.Epoch != epoch {
			return Selection{}, ErrEpochMismatch
		}
		records[index] = record
		valid[index] = true
	}

	bank0, bank0Agrees := agreeingBank(records, valid, 0)
	bank1, bank1Agrees := agreeingBank(records, valid, 2)
	if !bank0Agrees && !bank1Agrees {
		return Selection{}, ErrNoBank
	}

	selected := bank0
	selectedBank := 0
	if !bank0Agrees {
		selected = bank1
		selectedBank = 1
	} else if bank1Agrees && bank1 != bank0 {
		if bank1.Generation > bank0.Generation {
			selected = bank1
			selectedBank = 1
		} else if bank1.Generation == bank0.Generation {
			return Selection{}, ErrConflict
		}
	}

	result := Selection{Record: selected, Bank: selectedBank}
	for index, record := range records {
		if !valid[index] {
			continue
		}
		if record == selected {
			result.Matching[index] = true
			continue
		}
		if !adjacentMonotone(selected, record) {
			return Selection{}, ErrConflict
		}
	}
	return result, nil
}

func agreeingBank(records [4]storagewalfrontierrecord.Record, valid [4]bool, first int) (storagewalfrontierrecord.Record, bool) {
	if !valid[first] || !valid[first+1] || records[first] != records[first+1] {
		return storagewalfrontierrecord.Record{}, false
	}
	return records[first], true
}

func adjacentMonotone(selected, other storagewalfrontierrecord.Record) bool {
	if other.Generation < selected.Generation {
		return selected.Generation-other.Generation == 1 && other.LastCommitLSN < selected.LastCommitLSN
	}
	if other.Generation > selected.Generation {
		return other.Generation-selected.Generation == 1 && other.LastCommitLSN > selected.LastCommitLSN
	}
	return false
}
