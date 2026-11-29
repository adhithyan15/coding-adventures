// Package ftlmetadatacheckpointlayout reserves checkpoint fragments, authority,
// and a bounded metadata-log suffix within one protected NAND bank.
package ftlmetadatacheckpointlayout

import (
	"errors"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
)

// Bank selects one of the disjoint checkpoint banks.
type Bank uint8

const (
	BankA Bank = iota
	BankB
)

// Slot is one physical metadata page coordinate.
type Slot struct {
	Block int64
	Page  int64
}

// Reservation is ordered as data fragments, authority page, then log suffix.
type Reservation struct {
	Fragments []Slot
	Authority Slot
	Suffix    []Slot
}

// Layout is an admitted geometry and a detached two-bank block partition.
type Layout struct {
	pagesPerBlock int64
	banks         [2][]int64
	configured    bool
}

var (
	ErrUnconfigured      = errors.New("metadata checkpoint layout: unconfigured layout")
	ErrEmptyBank         = errors.New("metadata checkpoint layout: each bank must be nonempty")
	ErrBlock             = errors.New("metadata checkpoint layout: bank block is out of range")
	ErrBlockOrder        = errors.New("metadata checkpoint layout: bank blocks must be strictly ascending")
	ErrUnreservedBlock   = errors.New("metadata checkpoint layout: bank block is not reserved for metadata")
	ErrRepeatedBlock     = errors.New("metadata checkpoint layout: bank blocks overlap")
	ErrMissingAssignment = errors.New("metadata checkpoint layout: reserved metadata block is unassigned")
	ErrInvalidBank       = errors.New("metadata checkpoint layout: invalid bank")
	ErrFrameSize         = errors.New("metadata checkpoint layout: checkpoint frame size is out of range")
	ErrSuffixCount       = errors.New("metadata checkpoint layout: suffix slot count is negative")
	ErrInsufficientSpace = errors.New("metadata checkpoint layout: insufficient bank capacity")
)

// New admits the lower protected-block layout and an exact disjoint partition
// of every reserved block into two ascending checkpoint banks.
func New(metadata ftlmetadatalayout.Layout, bankA, bankB []int64) (Layout, error) {
	pagesPerBlock, excluded, err := metadata.BlockFence()
	if err != nil {
		return Layout{}, err
	}
	if len(bankA) == 0 || len(bankB) == 0 {
		return Layout{}, ErrEmptyBank
	}
	for _, blocks := range [][]int64{bankA, bankB} {
		for index, block := range blocks {
			if block < 0 || block >= int64(len(excluded)) {
				return Layout{}, ErrBlock
			}
			if index > 0 && block <= blocks[index-1] {
				return Layout{}, ErrBlockOrder
			}
			if !excluded[int(block)] {
				return Layout{}, ErrUnreservedBlock
			}
		}
	}
	var assigned [128]bool
	for _, block := range bankA {
		assigned[int(block)] = true
	}
	for _, block := range bankB {
		if assigned[int(block)] {
			return Layout{}, ErrRepeatedBlock
		}
		assigned[int(block)] = true
	}
	for block, reserved := range excluded {
		if reserved && !assigned[block] {
			return Layout{}, ErrMissingAssignment
		}
	}
	return Layout{
		pagesPerBlock: pagesPerBlock,
		banks:         [2][]int64{append([]int64(nil), bankA...), append([]int64(nil), bankB...)},
		configured:    true,
	}, nil
}

// Reserve allocates an exact physical bank prefix for frame fragments, one
// authority page, and the requested next-log suffix. Refusals return zero.
func (layout Layout) Reserve(bank Bank, frameBytes, suffixSlots int64) (Reservation, error) {
	blocks, fragments, bankCapacity, err := layout.reservationWidth(bank, frameBytes)
	if err != nil {
		return Reservation{}, err
	}
	if suffixSlots < 0 {
		return Reservation{}, ErrSuffixCount
	}
	baseSlots := fragments + 1
	if baseSlots > bankCapacity || suffixSlots > bankCapacity-baseSlots {
		return Reservation{}, ErrInsufficientSpace
	}
	fragmentCount := int(fragments)
	suffixCount := int(suffixSlots)
	reservation := Reservation{Fragments: make([]Slot, fragmentCount), Suffix: make([]Slot, suffixCount)}
	var coordinateIndex int64
	for _, block := range blocks {
		for page := int64(0); page < layout.pagesPerBlock; page++ {
			if coordinateIndex < fragments {
				reservation.Fragments[int(coordinateIndex)] = Slot{Block: block, Page: page}
			} else if coordinateIndex == fragments {
				reservation.Authority = Slot{Block: block, Page: page}
			} else {
				suffixIndex := int(coordinateIndex - baseSlots)
				reservation.Suffix[suffixIndex] = Slot{Block: block, Page: page}
			}
			coordinateIndex++
			if coordinateIndex == baseSlots+suffixSlots {
				return reservation, nil
			}
		}
	}
	// Capacity was checked against this exact bounded enumeration.
	return Reservation{}, ErrInsufficientSpace
}

// SuffixCapacity returns the number of log pages remaining after the exact
// checkpoint fragments and authority page fit in bank. It has no side effects.
func (layout Layout) SuffixCapacity(bank Bank, frameBytes int64) (int64, error) {
	_, fragments, bankCapacity, err := layout.reservationWidth(bank, frameBytes)
	if err != nil {
		return 0, err
	}
	baseSlots := fragments + 1
	if baseSlots > bankCapacity {
		return 0, ErrInsufficientSpace
	}
	return bankCapacity - baseSlots, nil
}

// reservationWidth shares layout, bank, frame-width and bank-capacity
// admission between Reserve and SuffixCapacity, in the established order.
func (layout Layout) reservationWidth(bank Bank, frameBytes int64) ([]int64, int64, int64, error) {
	if !layout.configured {
		return nil, 0, 0, ErrUnconfigured
	}
	if bank != BankA && bank != BankB {
		return nil, 0, 0, ErrInvalidBank
	}
	minimum := int64(ftlmetadatacheckpointrecord.HeaderSize + ftlmetadatacheckpointrecord.ChecksumSize)
	maximum := int64(ftlmetadatacheckpointrecord.MaxFrameSize)
	if frameBytes < minimum || frameBytes > maximum {
		return nil, 0, 0, ErrFrameSize
	}
	fragments := (frameBytes + ftlmappingrecord.FrameSize - 1) / ftlmappingrecord.FrameSize
	blocks := layout.banks[bank]
	capacity := int64(len(blocks)) * layout.pagesPerBlock
	return blocks, fragments, capacity, nil
}
