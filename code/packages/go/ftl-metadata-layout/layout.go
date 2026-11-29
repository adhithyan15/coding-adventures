// Package ftlmetadatalayout defines immutable block and page reservations for metadata.
package ftlmetadatalayout

import "errors"

const maxPhysicalPages = int64(128)

var (
	ErrGeometry      = errors.New("metadata layout: invalid geometry")
	ErrMetadataCount = errors.New("metadata layout: invalid metadata block count")
	ErrBlock         = errors.New("metadata layout: block index out of range")
	ErrMetadataOrder = errors.New("metadata layout: metadata blocks must be strictly increasing")
	ErrUnconfigured  = errors.New("metadata layout: unconfigured zero value")
)

// Layout owns a fixed physical geometry and ascending metadata block list.
// Its zero value is intentionally unconfigured.
type Layout struct {
	blockCount    int64
	pagesPerBlock int64
	metadata      []int64
}

// New validates geometry before assignment count and assignment contents.
func New(blockCount, pagesPerBlock int64, metadataBlocks []int64) (Layout, error) {
	if blockCount < 2 || pagesPerBlock < 1 || blockCount > maxPhysicalPages/pagesPerBlock {
		return Layout{}, ErrGeometry
	}
	if len(metadataBlocks) < 1 || int64(len(metadataBlocks)) > blockCount-1 {
		return Layout{}, ErrMetadataCount
	}
	for index, block := range metadataBlocks {
		if block < 0 || block >= blockCount {
			return Layout{}, ErrBlock
		}
		if index > 0 && block <= metadataBlocks[index-1] {
			return Layout{}, ErrMetadataOrder
		}
	}
	return Layout{
		blockCount:    blockCount,
		pagesPerBlock: pagesPerBlock,
		metadata:      append([]int64(nil), metadataBlocks...),
	}, nil
}

// Contains reports whether one signed block address is reserved for metadata.
func (layout Layout) Contains(block int64) (bool, error) {
	if !layout.configured() {
		return false, ErrUnconfigured
	}
	if block < 0 || block >= layout.blockCount {
		return false, ErrBlock
	}
	for _, metadataBlock := range layout.metadata {
		if metadataBlock == block {
			return true, nil
		}
	}
	return false, nil
}

// BlockFence returns the page width and a detached block reservation mask.
func (layout Layout) BlockFence() (pagesPerBlock int64, excluded []bool, err error) {
	if !layout.configured() {
		return 0, nil, ErrUnconfigured
	}
	excluded = make([]bool, int(layout.blockCount))
	for _, block := range layout.metadata {
		excluded[int(block)] = true
	}
	return layout.pagesPerBlock, excluded, nil
}

// PageFence expands block reservations into a detached ascending page mask.
func (layout Layout) PageFence() ([]bool, error) {
	if !layout.configured() {
		return nil, ErrUnconfigured
	}
	physicalPages := int(layout.blockCount * layout.pagesPerBlock)
	pages := make([]bool, physicalPages)
	for _, block := range layout.metadata {
		first := int(block * layout.pagesPerBlock)
		last := first + int(layout.pagesPerBlock)
		for page := first; page < last; page++ {
			pages[page] = true
		}
	}
	return pages, nil
}

func (layout Layout) configured() bool {
	return layout.blockCount >= 2 && layout.pagesPerBlock >= 1 && len(layout.metadata) >= 1
}
