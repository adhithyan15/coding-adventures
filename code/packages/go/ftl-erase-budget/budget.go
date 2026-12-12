// Package ftlerasebudget classifies remaining erase budget without owning media.
package ftlerasebudget

import "errors"

const (
	maxBlocks    = 128
	maxSafeCount = uint64(9_007_199_254_740_991)
)

var (
	ErrBlockCount     = errors.New("invalid erase-budget block count")
	ErrCeiling        = errors.New("invalid erase-budget ceiling")
	ErrCompletedCount = errors.New("completed erase count exceeds ceiling")
)

// State is the observable erase progress for one physical block.
type State struct {
	CompletedErases uint64
	IncompleteErase bool
}

// Eligibility describes which erase action the block may take next.
type Eligibility uint8

const (
	Ready Eligibility = iota
	ResumeOnly
	Exhausted
)

// Assessment is a detached per-block budget result.
type Assessment struct {
	CompletedErases uint64
	RemainingErases uint64
	IncompleteErase bool
	Eligibility     Eligibility
}

// Assess validates and classifies blocks in physical order. It never modifies
// the caller's slice and returns nil on every refusal.
func Assess(blocks []State, ceiling uint64) ([]Assessment, error) {
	if len(blocks) < 1 || len(blocks) > maxBlocks {
		return nil, ErrBlockCount
	}
	if ceiling > maxSafeCount {
		return nil, ErrCeiling
	}
	for _, block := range blocks {
		if block.CompletedErases > ceiling {
			return nil, ErrCompletedCount
		}
	}
	result := make([]Assessment, len(blocks))
	for index, block := range blocks {
		remaining := ceiling - block.CompletedErases
		eligibility := Ready
		if remaining == 0 {
			eligibility = Exhausted
		} else if block.IncompleteErase {
			eligibility = ResumeOnly
		}
		result[index] = Assessment{
			CompletedErases: block.CompletedErases,
			RemainingErases: remaining,
			IncompleteErase: block.IncompleteErase,
			Eligibility:     eligibility,
		}
	}
	return result, nil
}
