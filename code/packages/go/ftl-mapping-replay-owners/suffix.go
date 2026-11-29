package ftlmappingreplayowners

import (
	"errors"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
)

var (
	// ErrCheckpointOwnerOrder reports checkpoint owners not sorted by logical address.
	ErrCheckpointOwnerOrder = errors.New("mapping owner replay: checkpoint owners are not in logical order")
	// ErrCheckpointOwnerSequence reports an invalid or repeated checkpoint publication rank.
	ErrCheckpointOwnerSequence = errors.New("mapping owner replay: checkpoint owner publication rank is invalid")
)

// ReplayMappingSuffix restores current owners from a checkpoint and applies
// later mapping records in their original mixed-metadata sequence order.
func ReplayMappingSuffix(
	logicalCount, physicalCount int64,
	checkpointSequence uint64,
	checkpointOwners []Owner,
	records []ftlmappingrecord.Record,
) ([]Owner, error) {
	state, err := New(logicalCount, physicalCount)
	if err != nil {
		return nil, err
	}

	ownerCapacity := len(checkpointOwners)
	if ownerCapacity > int(logicalCount) {
		ownerCapacity = int(logicalCount)
	}
	owners := make([]Owner, 0, ownerCapacity)
	seenPhysical := make(map[int64]struct{}, ownerCapacity)
	seenPublication := make(map[uint64]struct{}, ownerCapacity)
	var previousLogical int64
	for index, owner := range checkpointOwners {
		if owner.Logical < 0 || owner.Logical >= logicalCount {
			return nil, ftlpagemap.ErrInvalidLogicalPage
		}
		if owner.Physical < 0 || owner.Physical >= physicalCount {
			return nil, ftlpagemap.ErrInvalidPhysicalPage
		}
		if owner.CompletedErases > ftlmappingrecord.MaxCompletedErases {
			return nil, ftlmappingrecord.ErrEraseCount
		}
		if owner.PublicationSequence == 0 || owner.PublicationSequence > checkpointSequence {
			return nil, ErrCheckpointOwnerSequence
		}
		if _, duplicate := seenPublication[owner.PublicationSequence]; duplicate {
			return nil, ErrCheckpointOwnerSequence
		}
		if index > 0 && owner.Logical <= previousLogical {
			return nil, ErrCheckpointOwnerOrder
		}
		if _, duplicate := seenPhysical[owner.Physical]; duplicate {
			return nil, ErrTargetOccupied
		}
		seenPhysical[owner.Physical] = struct{}{}
		seenPublication[owner.PublicationSequence] = struct{}{}
		owners = append(owners, owner)
		previousLogical = owner.Logical
	}
	state.owners = owners

	previousSequence := checkpointSequence
	for _, record := range records {
		if _, err := ftlmappingrecord.Encode(record); err != nil {
			return nil, err
		}
		if record.Sequence <= previousSequence {
			return nil, ErrProjectionOrder
		}
		nextOwners, err := applyOwnerTransition(state, record)
		if err != nil {
			return nil, err
		}
		state.owners = nextOwners
		previousSequence = record.Sequence
	}
	return state.Owners(), nil
}
