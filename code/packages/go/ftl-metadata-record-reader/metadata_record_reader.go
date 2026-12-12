// Package ftlmetadatarecordreader composes a protected physical page read with
// the mixed mapping and erase-intent record classifier.
package ftlmetadatarecordreader

import (
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

// Observation preserves the physical erase generation separately from the
// selected record's own generation fields.
type Observation struct {
	Block           int64
	Page            int64
	CompletedErases uint64
	Slot            ftlmetadatarecordslot.Observation
}

// ObserveSlot qualifies a protected read before interpreting its detached
// bytes as either supported metadata record family.
func ObserveSlot(
	block nandblockerasecuts.Block,
	profile nandinservicereadfaults.Profile,
	blockIndex, pageIndex int64,
) (Observation, error) {
	raw, err := ftlmetadataslotreader.ObserveRawSlot(block, profile, blockIndex, pageIndex)
	if err != nil {
		return Observation{}, err
	}
	slot, err := ftlmetadatarecordslot.Inspect(nandpageprogramcuts.PageState{
		Bytes: raw.Bytes[:], Programmed: raw.Programmed,
	})
	if err != nil {
		return Observation{}, err
	}
	return Observation{
		Block: raw.Block, Page: raw.Page, CompletedErases: raw.CompletedErases,
		Slot: slot,
	}, nil
}
