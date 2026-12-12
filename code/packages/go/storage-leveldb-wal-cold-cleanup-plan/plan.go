// Package storageleveldbwalcoldcleanupplan plans cold-open WAL retention
// without opening, removing, or syncing files.
package storageleveldbwalcoldcleanupplan

import (
	"slices"

	storageleveldbfilename "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-file-name"
	storageleveldbwalcatalog "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-wal-catalog"
)

// Input is one successful directory discovery projection. ObservedNames must
// be the detached names returned by DiscoverWithFileNames from the same
// manifest whose LogNumber and PrevLogNumber are supplied here. This planner
// reproduces LevelDB's parsed-WAL retention predicate; it does not attest the
// provenance of caller-provided fields.
type Input struct {
	ObservedNames []string
	LogNumber     uint64
	PrevLogNumber uint64
}

// Plan partitions observed WAL basenames. Keep and Obsolete retain exact
// spellings and are sorted by number and then basename. Obsolete is evidence
// only; a later owner-controlled effect must separately authorize removals.
type Plan struct {
	Keep     []storageleveldbwalcatalog.Log
	Obsolete []storageleveldbwalcatalog.Log
}

// Compose returns the exact observed WAL names retained by LevelDB 1.23's
// obsolete-file rule (number >= LogNumber or number == PrevLogNumber) and
// those that rule considers obsolete. Invalid/non-WAL names are ignored.
// Repeated exact spellings are deduplicated. Distinct aliases of selected
// positive logs retain walcatalog.Select's ErrDuplicateLogNumber refusal;
// distinct obsolete aliases remain separate exact entries, matching upstream
// per-basename deletion consideration. The parsed zero file is retained when
// either threshold semantics (`LogNumber == 0`) or previous-number equality
// (`PrevLogNumber == 0`) retains it, even though recovery selection ignores
// log number zero.
func Compose(input Input) (Plan, error) {
	if _, err := storageleveldbwalcatalog.Select(input.ObservedNames, input.LogNumber, input.PrevLogNumber); err != nil {
		return Plan{}, err
	}
	seen := make(map[string]struct{}, len(input.ObservedNames))
	var plan Plan
	for _, name := range input.ObservedNames {
		file, err := storageleveldbfilename.Parse(name)
		if err != nil || file.Kind != storageleveldbfilename.Log {
			continue
		}
		if _, duplicate := seen[name]; duplicate {
			continue
		}
		seen[name] = struct{}{}
		log := storageleveldbwalcatalog.Log{Number: file.Number, Name: name}
		if file.Number >= input.LogNumber || file.Number == input.PrevLogNumber {
			plan.Keep = append(plan.Keep, log)
		} else {
			plan.Obsolete = append(plan.Obsolete, log)
		}
	}
	sortLogs(plan.Keep)
	sortLogs(plan.Obsolete)
	return plan, nil
}

func sortLogs(logs []storageleveldbwalcatalog.Log) {
	slices.SortFunc(logs, func(left, right storageleveldbwalcatalog.Log) int {
		if left.Number < right.Number {
			return -1
		}
		if left.Number > right.Number {
			return 1
		}
		if left.Name < right.Name {
			return -1
		}
		if left.Name > right.Name {
			return 1
		}
		return 0
	})
}
