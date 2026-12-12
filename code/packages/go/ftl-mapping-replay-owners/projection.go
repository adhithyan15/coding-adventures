package ftlmappingreplayowners

import (
	"errors"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
)

// ErrProjectionOrder reports a repeated or descending original mapping rank.
var ErrProjectionOrder = errors.New("mapping owner replay: projection ranks are not increasing")

// ReplayMappingProjection reconstructs current owners from an ordered mapping
// projection while preserving the original mixed-stream sequence ranks.
func ReplayMappingProjection(
	logicalCount, physicalCount int64,
	records []ftlmappingrecord.Record,
) ([]Owner, error) {
	state, err := New(logicalCount, physicalCount)
	if err != nil {
		return nil, err
	}
	var previous uint64
	for index, record := range records {
		if _, err := ftlmappingrecord.Encode(record); err != nil {
			return nil, err
		}
		if index > 0 && record.Sequence <= previous {
			return nil, ErrProjectionOrder
		}
		owners, err := applyOwnerTransition(state, record)
		if err != nil {
			return nil, err
		}
		state.owners = owners
		previous = record.Sequence
	}
	return state.Owners(), nil
}
