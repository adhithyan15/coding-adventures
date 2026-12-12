// Package ftlmappingreplayowners applies an admitted mapping record to a
// temporary, immutable owner set. It does not qualify owners against terminal
// NAND media; that is a later recovery gate.
package ftlmappingreplayowners

import (
	"errors"
	"sort"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingreplaysequence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-sequence"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
)

var (
	// ErrHistoryConflict reports a record inconsistent with its current owner.
	ErrHistoryConflict = errors.New("mapping owner replay: record conflicts with current owner history")
	// ErrTargetOccupied reports a publication whose physical page is already owned.
	ErrTargetOccupied = errors.New("mapping owner replay: publication target already has a current owner")
)

// Owner records the durable publication that currently owns one logical page.
type Owner struct {
	Logical             int64
	Physical            int64
	PublicationSequence uint64
	CompletedErases     uint64
}

// State is an immutable replay cursor and its sorted current-owner set.
// New creates the only configured form; the zero value is unconfigured.
type State struct {
	logicalCount  int64
	physicalCount int64
	cursor        ftlmappingreplaysequence.Cursor
	owners        []Owner
}

// New constructs an empty owner replay state using page-map geometry bounds.
func New(logicalCount, physicalCount int64) (State, error) {
	if _, err := ftlpagemap.New(logicalCount, physicalCount); err != nil {
		return State{}, err
	}
	return State{logicalCount: logicalCount, physicalCount: physicalCount}, nil
}

// Apply admits record order first, then checks addresses and owner semantics.
// A semantic refusal preserves both the sequence cursor and owner set. Exact
// duplicates are returned unchanged without applying the record twice.
func Apply(
	state State,
	record ftlmappingrecord.Record,
) (State, ftlmappingreplaysequence.Outcome, error) {
	if err := state.configured(); err != nil {
		return state, ftlmappingreplaysequence.Outcome{}, err
	}
	nextCursor, outcome, err := ftlmappingreplaysequence.Admit(state.cursor, record)
	if err != nil {
		return state, ftlmappingreplaysequence.Outcome{}, err
	}
	if outcome.Kind == ftlmappingreplaysequence.Duplicate {
		return state, outcome, nil
	}

	owners, err := applyOwnerTransition(state, record)
	if err != nil {
		return state, ftlmappingreplaysequence.Outcome{}, err
	}
	next := state
	next.cursor = nextCursor
	next.owners = owners
	return next, outcome, nil
}

// applyOwnerTransition applies admitted mapping semantics without changing a
// replay cursor. Both contiguous replay and projection replay use this path.
func applyOwnerTransition(state State, record ftlmappingrecord.Record) ([]Owner, error) {
	if record.Logical < 0 || record.Logical >= state.logicalCount {
		return nil, ftlpagemap.ErrInvalidLogicalPage
	}
	if record.Physical < 0 || record.Physical >= state.physicalCount {
		return nil, ftlpagemap.ErrInvalidPhysicalPage
	}

	logicalIndex, hasOwner := state.ownerIndex(record.Logical)
	priorSequence := uint64(0)
	if hasOwner {
		priorSequence = state.owners[logicalIndex].PublicationSequence
	}
	if record.PriorPublication != priorSequence {
		return nil, ErrHistoryConflict
	}

	var owners []Owner
	switch record.Kind {
	case ftlmappingrecord.Publish:
		for _, owner := range state.owners {
			if owner.Physical == record.Physical {
				return nil, ErrTargetOccupied
			}
		}
		owners = append([]Owner(nil), state.owners...)
		replacement := Owner{
			Logical: record.Logical, Physical: record.Physical,
			PublicationSequence: record.Sequence, CompletedErases: record.CompletedErases,
		}
		if hasOwner {
			owners[logicalIndex] = replacement
		} else {
			owners = append(owners, Owner{})
			copy(owners[logicalIndex+1:], owners[logicalIndex:])
			owners[logicalIndex] = replacement
		}
	case ftlmappingrecord.Lose:
		if !hasOwner {
			return nil, ErrHistoryConflict
		}
		owner := state.owners[logicalIndex]
		if record.Physical != owner.Physical || record.CompletedErases != owner.CompletedErases {
			return nil, ErrHistoryConflict
		}
		owners = append([]Owner(nil), state.owners...)
		copy(owners[logicalIndex:], owners[logicalIndex+1:])
		owners = owners[:len(owners)-1]
	default:
		return nil, ErrHistoryConflict
	}
	return owners, nil
}

// LookupOwner returns a scalar copy of one current logical owner.
func (state State) LookupOwner(logical int64) (Owner, bool, error) {
	if err := state.configured(); err != nil {
		return Owner{}, false, err
	}
	if logical < 0 || logical >= state.logicalCount {
		return Owner{}, false, ftlpagemap.ErrInvalidLogicalPage
	}
	index, found := state.ownerIndex(logical)
	if !found {
		return Owner{}, false, nil
	}
	return state.owners[index], true, nil
}

// Owners returns a detached ascending-logical snapshot of current owners.
func (state State) Owners() []Owner {
	return append([]Owner(nil), state.owners...)
}

// LastSequence reports the last successfully applied record rank.
func (state State) LastSequence() (uint64, bool) {
	record, present := state.cursor.Last()
	return record.Sequence, present
}

func (state State) configured() error {
	if state.logicalCount == 0 {
		return ftlpagemap.ErrInvalidGeometry
	}
	return nil
}

func (state State) ownerIndex(logical int64) (int, bool) {
	index := sort.Search(len(state.owners), func(index int) bool {
		return state.owners[index].Logical >= logical
	})
	return index, index < len(state.owners) && state.owners[index].Logical == logical
}
