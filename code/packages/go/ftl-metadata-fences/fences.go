// Package ftlmetadatafences combines immutable metadata reservations and
// allocation-retirement status into a detached block-level observation.
package ftlmetadatafences

import (
	"errors"
	"fmt"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
)

var (
	ErrGeometryMismatch      = errors.New("metadata fences: layout and ledger geometry mismatch")
	ErrMetadataBlockExcluded = errors.New("metadata fences: a metadata block is already unavailable for allocation")
)

// Fences is one detached view of protected metadata blocks and all blocks
// excluded from data allocation.
type Fences struct {
	PagesPerBlock int64
	Metadata      []bool
	DataExcluded  []bool
}

// MetadataBlockExcluded identifies a reserved metadata block whose lifecycle
// status already excludes it from ordinary allocation.
type MetadataBlockExcluded struct {
	Block int64
}

func (failure MetadataBlockExcluded) Error() string {
	return fmt.Sprintf("%v: block %d", ErrMetadataBlockExcluded, failure.Block)
}

// Unwrap supports errors.Is while retaining the first conflicting block.
func (failure MetadataBlockExcluded) Unwrap() error { return ErrMetadataBlockExcluded }

// ObserveFences returns a detached metadata reservation and its union with
// ledger exclusions. Layout errors take precedence over ledger errors.
func ObserveFences(layout ftlmetadatalayout.Layout, ledger ftlallocationretirement.Ledger) (Fences, error) {
	metadataWidth, metadataMask, err := layout.BlockFence()
	if err != nil {
		return Fences{}, err
	}
	ledgerWidth, ledgerMask, err := ledger.BlockFence()
	if err != nil {
		return Fences{}, err
	}
	if metadataWidth != ledgerWidth || len(metadataMask) != len(ledgerMask) {
		return Fences{}, ErrGeometryMismatch
	}
	combined := make([]bool, len(metadataMask))
	for block := range metadataMask {
		if metadataMask[block] && ledgerMask[block] {
			return Fences{}, MetadataBlockExcluded{Block: int64(block)}
		}
		combined[block] = metadataMask[block] || ledgerMask[block]
	}
	return Fences{
		PagesPerBlock: metadataWidth,
		Metadata:      metadataMask,
		DataExcluded:  combined,
	}, nil
}
