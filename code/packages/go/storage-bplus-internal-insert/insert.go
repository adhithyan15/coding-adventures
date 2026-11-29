// Package storagebplusinternalinsert inserts and splits ordered B+ internal pages.
package storagebplusinternalinsert

import (
	"bytes"
	"errors"

	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storageslottedpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-slotted-page"
)

var (
	ErrDuplicateSeparator = errors.New("B+ internal separator already exists")
	ErrNoInternalSplit    = errors.New("B+ internal page has no feasible split")
)

// Plan contains either one fitting insertion or two split children and their promoted key.
type Plan struct {
	Left      []byte
	Right     []byte
	Separator []byte
}

// Insert adds separator and its right child while preserving the original leftmost route.
// The source is decoded before any insertion checks. Success returns a detached page;
// refusals return nil and do not mutate caller-owned input.
func Insert(page, separator []byte, rightPage int64) ([]byte, error) {
	decoded, separators, err := orderedInsertion(page, separator, rightPage)
	if err != nil {
		return nil, err
	}
	return storagebplusinternalpage.Encode(int64(len(page)), storagebplusinternalpage.Internal{
		LeftPage: decoded.LeftPage, Separators: separators,
	})
}

// PlanInsert first admits the same ordered insertion as Insert. A fitting page
// returns in Left alone; only the exact slotted-page capacity refusal is eligible
// for splitting. Candidate cost is proportional to its retained encoded demand.
func PlanInsert(page, separator []byte, rightPage int64) (Plan, error) {
	decoded, separators, err := orderedInsertion(page, separator, rightPage)
	if err != nil {
		return Plan{}, err
	}
	width := int64(len(page))
	inserted, err := storagebplusinternalpage.Encode(width, storagebplusinternalpage.Internal{
		LeftPage: decoded.LeftPage, Separators: separators,
	})
	if err == nil {
		return Plan{Left: inserted}, nil
	}
	if !errors.Is(err, storageslottedpage.ErrPageFull) {
		return Plan{}, err
	}
	if !validRightPage(rightPage) {
		return Plan{}, storagebplusinternalpage.ErrChildPage
	}

	return splitInserted(width, decoded.LeftPage, separators)
}

// orderedInsertion is shared by Insert and PlanInsert so duplicate and codec
// validation order stays identical before either path encodes a page.
func orderedInsertion(page, separator []byte, rightPage int64) (storagebplusinternalpage.Internal, []storagebplusinternalpage.Separator, error) {
	decoded, err := storagebplusinternalpage.Decode(page)
	if err != nil {
		return storagebplusinternalpage.Internal{}, nil, err
	}

	index := len(decoded.Separators)
	for i := range decoded.Separators {
		comparison := bytes.Compare(separator, decoded.Separators[i].Key)
		if comparison == 0 {
			return storagebplusinternalpage.Internal{}, nil, ErrDuplicateSeparator
		}
		if comparison < 0 {
			index = i
			break
		}
	}

	separators := make([]storagebplusinternalpage.Separator, len(decoded.Separators)+1)
	copy(separators, decoded.Separators[:index])
	separators[index] = storagebplusinternalpage.Separator{Key: append([]byte(nil), separator...), RightPage: rightPage}
	copy(separators[index+1:], decoded.Separators[index:])
	return decoded, separators, nil
}

const (
	internalBaseDemand     int64  = 36
	separatorFixedDemand   int64  = 20
	maxPortableChildPageID uint64 = 9_007_199_254_740_991
)

func validRightPage(page int64) bool {
	return page >= 0 && uint64(page) < maxPortableChildPageID
}

func splitInserted(width int64, leftmost int64, separators []storagebplusinternalpage.Separator) (Plan, error) {
	var total int64
	maximumKeyBytes := width - internalBaseDemand - separatorFixedDemand
	for _, separator := range separators {
		keyBytes := int64(len(separator.Key))
		if keyBytes > maximumKeyBytes {
			return Plan{}, ErrNoInternalSplit
		}
		total += separatorFixedDemand + keyBytes
	}

	bestOrdinal := -1
	bestDifference := int64(-1)
	var prefix int64
	for ordinal, promoted := range separators {
		weight := separatorFixedDemand + int64(len(promoted.Key))
		leftDemand := internalBaseDemand + prefix
		rightDemand := internalBaseDemand + total - prefix - weight
		singleDemand := internalBaseDemand + separatorFixedDemand + int64(len(promoted.Key))
		if leftDemand <= width && rightDemand <= width && singleDemand <= width {
			difference := leftDemand - rightDemand
			if difference < 0 {
				difference = -difference
			}
			if bestOrdinal < 0 || difference < bestDifference {
				bestOrdinal = ordinal
				bestDifference = difference
			}
		}
		prefix += weight
	}
	if bestOrdinal < 0 {
		return Plan{}, ErrNoInternalSplit
	}

	promoted := separators[bestOrdinal]
	left, err := storagebplusinternalpage.Encode(width, storagebplusinternalpage.Internal{
		LeftPage: leftmost, Separators: separators[:bestOrdinal],
	})
	if err != nil {
		return Plan{}, err
	}
	right, err := storagebplusinternalpage.Encode(width, storagebplusinternalpage.Internal{
		LeftPage: promoted.RightPage, Separators: separators[bestOrdinal+1:],
	})
	if err != nil {
		return Plan{}, err
	}
	return Plan{Left: left, Right: right, Separator: append([]byte(nil), promoted.Key...)}, nil
}
