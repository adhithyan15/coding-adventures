package ftlallocationretirement

import "errors"

const (
	minimumPhysicalPages int64 = 2
	maximumPhysicalPages int64 = 128
)

// Stable refusal classes for invalid geometry, addresses, or transitions.
var (
	ErrGeometry          = errors.New("invalid allocation-retirement geometry")
	ErrTooManyFactoryBad = errors.New("too many factory-bad blocks")
	ErrBlock             = errors.New("block index out of range")
	ErrFactoryBadOrder   = errors.New("factory-bad blocks must be strictly increasing")
	ErrUnconfigured      = errors.New("allocation-retirement ledger is unconfigured")
	ErrFactoryBad        = errors.New("factory-bad block cannot be retired")
	ErrOccupancy         = errors.New("invalid block occupancy")
	ErrNotDraining       = errors.New("block is not draining")
	ErrBlockOccupied     = errors.New("block still has live or reserved pages")
)

// Status is the allocation lifecycle state of one erase block.
type Status uint8

const (
	// Available blocks may be considered by an allocator.
	Available Status = iota
	// FactoryBad blocks were defective before first allocation.
	FactoryBad
	// Draining blocks are excluded while their readable pages are evacuated.
	Draining
	// Retired blocks are permanently excluded after their contents are gone.
	Retired
)

// String returns the stable fixture spelling for a status.
func (status Status) String() string {
	switch status {
	case Available:
		return "available"
	case FactoryBad:
		return "factory_bad"
	case Draining:
		return "draining"
	case Retired:
		return "retired"
	default:
		return "unknown"
	}
}

// Occupancy is the current page-map claim for one physical block.
type Occupancy struct {
	LivePages     int64
	ReservedPages int64
}

// Ledger is an immutable block-status table. Its private status slice is
// constructed once and copied before every accepted transition.
type Ledger struct {
	physicalPages int64
	pagesPerBlock int64
	blocks        []Status
}

// New validates geometry, then factory-list length, then each signed block
// address and its strict order. The returned ledger owns its status table.
func New(physicalPages, pagesPerBlock int64, factoryBad []int64) (Ledger, error) {
	if physicalPages < minimumPhysicalPages || physicalPages > maximumPhysicalPages ||
		pagesPerBlock < 1 || pagesPerBlock > physicalPages || physicalPages%pagesPerBlock != 0 {
		return Ledger{}, ErrGeometry
	}
	blockCount := physicalPages / pagesPerBlock
	if int64(len(factoryBad)) > blockCount {
		return Ledger{}, ErrTooManyFactoryBad
	}
	for index, block := range factoryBad {
		if block < 0 || block >= blockCount {
			return Ledger{}, ErrBlock
		}
		if index > 0 && block <= factoryBad[index-1] {
			return Ledger{}, ErrFactoryBadOrder
		}
	}
	blocks := make([]Status, int(blockCount))
	for _, block := range factoryBad {
		blocks[int(block)] = FactoryBad
	}
	return Ledger{physicalPages: physicalPages, pagesPerBlock: pagesPerBlock, blocks: blocks}, nil
}

func (ledger Ledger) configured() bool {
	return ledger.physicalPages >= minimumPhysicalPages && ledger.physicalPages <= maximumPhysicalPages &&
		ledger.pagesPerBlock >= 1 && ledger.pagesPerBlock <= ledger.physicalPages &&
		ledger.physicalPages%ledger.pagesPerBlock == 0 &&
		int64(len(ledger.blocks)) == ledger.physicalPages/ledger.pagesPerBlock
}

func (ledger Ledger) validBlock(block int64) bool {
	return block >= 0 && block < int64(len(ledger.blocks))
}

// Status returns one block's current allocation lifecycle state.
func (ledger Ledger) Status(block int64) (Status, error) {
	if !ledger.configured() {
		return 0, ErrUnconfigured
	}
	if !ledger.validBlock(block) {
		return 0, ErrBlock
	}
	return ledger.blocks[int(block)], nil
}

// BeginRetirement monotonically excludes an available block. Retrying a
// draining or retired transition succeeds without modifying its predecessor.
func (ledger Ledger) BeginRetirement(block int64) (Ledger, error) {
	if !ledger.configured() {
		return ledger, ErrUnconfigured
	}
	if !ledger.validBlock(block) {
		return ledger, ErrBlock
	}
	switch ledger.blocks[int(block)] {
	case FactoryBad:
		return ledger, ErrFactoryBad
	case Draining, Retired:
		return ledger, nil
	case Available:
		result := ledger.clone()
		result.blocks[int(block)] = Draining
		return result, nil
	default:
		return ledger, ErrGeometry
	}
}

// CompleteRetirement marks an empty draining block retired. Occupancy is
// validated before the block lifecycle state so malformed claims have one
// stable refusal independent of the current status.
func (ledger Ledger) CompleteRetirement(block int64, occupancy Occupancy) (Ledger, error) {
	if !ledger.configured() {
		return ledger, ErrUnconfigured
	}
	if !ledger.validBlock(block) {
		return ledger, ErrBlock
	}
	if !ledger.validOccupancy(occupancy) {
		return ledger, ErrOccupancy
	}
	switch ledger.blocks[int(block)] {
	case FactoryBad:
		return ledger, ErrFactoryBad
	case Available:
		return ledger, ErrNotDraining
	case Draining, Retired:
		if occupancy.LivePages != 0 || occupancy.ReservedPages != 0 {
			return ledger, ErrBlockOccupied
		}
		if ledger.blocks[int(block)] == Retired {
			return ledger, nil
		}
		result := ledger.clone()
		result.blocks[int(block)] = Retired
		return result, nil
	default:
		return ledger, ErrGeometry
	}
}

func (ledger Ledger) validOccupancy(occupancy Occupancy) bool {
	if occupancy.LivePages < 0 || occupancy.LivePages > ledger.pagesPerBlock ||
		occupancy.ReservedPages < 0 || occupancy.ReservedPages > 1 {
		return false
	}
	return occupancy.LivePages <= ledger.pagesPerBlock-occupancy.ReservedPages
}

// BlockFence returns the configured erase-block width and a detached
// physical-block-order allocation mask. Factory-bad, draining, and retired
// blocks are fenced from future allocation.
func (ledger Ledger) BlockFence() (int64, []bool, error) {
	if !ledger.configured() {
		return 0, nil, ErrUnconfigured
	}
	mask := make([]bool, len(ledger.blocks))
	for block, status := range ledger.blocks {
		mask[block] = statusExcluded(status)
	}
	return ledger.pagesPerBlock, mask, nil
}

func statusExcluded(status Status) bool {
	return status != Available
}

// ExcludedPages returns a detached physical-page-order allocation mask. Every
// page in any non-available block remains fenced from future allocation.
func (ledger Ledger) ExcludedPages() ([]bool, error) {
	if !ledger.configured() {
		return nil, ErrUnconfigured
	}
	pageMask := make([]bool, int(ledger.physicalPages))
	for block, status := range ledger.blocks {
		if !statusExcluded(status) {
			continue
		}
		first := int64(block) * ledger.pagesPerBlock
		for page := first; page < first+ledger.pagesPerBlock; page++ {
			pageMask[int(page)] = true
		}
	}
	return pageMask, nil
}

func (ledger Ledger) clone() Ledger {
	ledger.blocks = append([]Status(nil), ledger.blocks...)
	return ledger
}
