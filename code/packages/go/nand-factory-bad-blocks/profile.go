// Package nandfactorybadblocks provides immutable factory-defect metadata for
// logical NAND blocks.
package nandfactorybadblocks

import (
	"errors"
	"slices"
)

const (
	maxBlocks        = 1_024
	maxPagesPerBlock = 256
)

var (
	ErrGeometry         = errors.New("factory profile geometry outside supported range")
	ErrTooManyBadBlocks = errors.New("too many factory-bad blocks")
	ErrBlock            = errors.New("block index out of range")
	ErrBadBlockOrder    = errors.New("factory-bad blocks must be strictly increasing")
	ErrPage             = errors.New("page index out of range")
	ErrFactoryBadBlock  = errors.New("read address belongs to a factory-bad block")
	ErrUnconfigured     = errors.New("factory bad-block profile is unconfigured")
)

// Profile is immutable after construction. It owns a private ordered copy of
// the factory defect list.
type Profile struct {
	blocks        int
	pagesPerBlock int
	badBlocks     []int
	configured    bool
}

// New validates geometry and factory addresses, then snapshots the list.
func New(blocks, pagesPerBlock int, badBlocks []int) (Profile, error) {
	if blocks < 1 || blocks > maxBlocks || pagesPerBlock < 1 || pagesPerBlock > maxPagesPerBlock {
		return Profile{}, ErrGeometry
	}
	if len(badBlocks) > blocks {
		return Profile{}, ErrTooManyBadBlocks
	}
	previous := -1
	for _, block := range badBlocks {
		if block < 0 || block >= blocks {
			return Profile{}, ErrBlock
		}
		if block <= previous {
			return Profile{}, ErrBadBlockOrder
		}
		previous = block
	}
	owned := append([]int(nil), badBlocks...)
	return Profile{blocks: blocks, pagesPerBlock: pagesPerBlock, badBlocks: owned, configured: true}, nil
}

// CheckRead checks configuration, block, page and permanent block status.
func (profile Profile) CheckRead(block, page int) error {
	if !profile.configured {
		return ErrUnconfigured
	}
	if block < 0 || block >= profile.blocks {
		return ErrBlock
	}
	if page < 0 || page >= profile.pagesPerBlock {
		return ErrPage
	}
	if _, found := slices.BinarySearch(profile.badBlocks, block); found {
		return ErrFactoryBadBlock
	}
	return nil
}

// BadBlocks returns an independently owned ascending slice.
func (profile Profile) BadBlocks() []int {
	return append([]int{}, profile.badBlocks...)
}
