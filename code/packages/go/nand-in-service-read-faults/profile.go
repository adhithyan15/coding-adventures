// Package nandinservicereadfaults models permanently unreadable NAND blocks
// discovered after a device has been configured.
package nandinservicereadfaults

import "errors"

const (
	maxBlocks        = 1_024
	maxPagesPerBlock = 256
)

var (
	ErrGeometry         = errors.New("in-service read-fault geometry outside supported range")
	ErrUnconfigured     = errors.New("in-service read-fault profile is unconfigured")
	ErrBlock            = errors.New("block index out of range")
	ErrPage             = errors.New("page index out of range")
	ErrBlockUnavailable = errors.New("block is permanently unavailable for reads")
)

// Profile is an immutable value. Its private mask is shared only between
// immutable snapshots; MarkUnavailable copies it before changing a bit.
type Profile struct {
	pagesPerBlock int
	unavailable   []bool
}

// New validates and configures a profile in which every block is readable.
func New(blocks, pagesPerBlock int) (Profile, error) {
	if blocks < 1 || blocks > maxBlocks || pagesPerBlock < 1 || pagesPerBlock > maxPagesPerBlock {
		return Profile{}, ErrGeometry
	}
	return Profile{
		pagesPerBlock: pagesPerBlock,
		unavailable:   make([]bool, blocks),
	}, nil
}

// Geometry reports the configured dimensions, or zeroes for an empty value.
func (profile Profile) Geometry() (blocks, pagesPerBlock int) {
	if len(profile.unavailable) == 0 {
		return 0, 0
	}
	return len(profile.unavailable), profile.pagesPerBlock
}

// MarkUnavailable returns an immutable successor with block permanently
// unreadable. A repeated mark is idempotent and preserves the same value.
func (profile Profile) MarkUnavailable(block int) (Profile, error) {
	if len(profile.unavailable) == 0 {
		return profile, ErrUnconfigured
	}
	if block < 0 || block >= len(profile.unavailable) {
		return profile, ErrBlock
	}
	if profile.unavailable[block] {
		return profile, nil
	}
	mask := append([]bool(nil), profile.unavailable...)
	mask[block] = true
	profile.unavailable = mask
	return profile, nil
}

// CheckRead applies configuration, block and page validation before checking
// whether the physical block has become permanently unavailable.
func (profile Profile) CheckRead(block, page int) error {
	if len(profile.unavailable) == 0 {
		return ErrUnconfigured
	}
	if block < 0 || block >= len(profile.unavailable) {
		return ErrBlock
	}
	if page < 0 || page >= profile.pagesPerBlock {
		return ErrPage
	}
	if profile.unavailable[block] {
		return ErrBlockUnavailable
	}
	return nil
}

// UnavailableBlocks returns an independently owned ascending list.
func (profile Profile) UnavailableBlocks() []int {
	blocks := make([]int, 0)
	if len(profile.unavailable) == 0 {
		return blocks
	}
	for block, unavailable := range profile.unavailable {
		if unavailable {
			blocks = append(blocks, block)
		}
	}
	return blocks
}
