// Package ftleraseintentset binds caller-selected erase intents to every
// incomplete block in an ordered terminal image.
package ftleraseintentset

import (
	"errors"

	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlprotectederaseintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
)

var (
	ErrBlockCountMismatch         = errors.New("erase intent set: image block count differs from geometry")
	ErrPageCountMismatch          = errors.New("erase intent set: block page count differs from geometry")
	ErrSelectionOutOfRange        = errors.New("erase intent set: selected block is outside geometry")
	ErrSelectionForCompletedBlock = errors.New("erase intent set: selection names a completed block")
	ErrDuplicateSelection         = errors.New("erase intent set: duplicate block selection")
	ErrMissingSelection           = errors.New("erase intent set: incomplete block has no selection")
)

// Selection is one record already chosen by recovery and its expected stream
// sequence. This package does not select records from a stream.
type Selection struct {
	Block    int64
	Sequence uint64
	Record   ftlmetadatarecordreader.Observation
}

// BindSelectedSet matches exactly one supplied selection to every incomplete
// block and returns bindings in ascending target-block order. Any refusal
// returns a nil result, including failures after earlier blocks bound.
func BindSelectedSet(
	geometry ftleraseroleevidence.Geometry,
	blocks []nandblockerasecuts.Block,
	selections []Selection,
) ([]ftlprotectederaseintent.Binding, error) {
	if err := ftleraseroleevidence.ValidateGeometry(geometry); err != nil {
		return nil, err
	}
	blockCount := int(geometry.BlockCount)
	if len(blocks) != blockCount {
		return nil, ErrBlockCountMismatch
	}
	pageCount := int(geometry.PagesPerBlock)
	incompleteCount := 0
	for _, block := range blocks {
		if len(block.Pages) != pageCount {
			return nil, ErrPageCountMismatch
		}
		if block.CompletedErases > geometry.MaxCompletedErases {
			return nil, ftleraseroleevidence.ErrInvalidEraseCount
		}
		if block.IncompleteErase {
			incompleteCount++
		}
	}

	selected := make([]bool, blockCount)
	selectionIndex := make([]int, blockCount)
	for index, selection := range selections {
		if selection.Block < 0 || selection.Block >= geometry.BlockCount {
			return nil, ErrSelectionOutOfRange
		}
		blockIndex := int(selection.Block)
		if !blocks[blockIndex].IncompleteErase {
			return nil, ErrSelectionForCompletedBlock
		}
		if selected[blockIndex] {
			return nil, ErrDuplicateSelection
		}
		selected[blockIndex] = true
		selectionIndex[blockIndex] = index
	}
	for blockIndex, block := range blocks {
		if block.IncompleteErase && !selected[blockIndex] {
			return nil, ErrMissingSelection
		}
	}

	bindings := make([]ftlprotectederaseintent.Binding, 0, incompleteCount)
	for blockIndex, block := range blocks {
		if !block.IncompleteErase {
			continue
		}
		selection := selections[selectionIndex[blockIndex]]
		programmed := make([]bool, pageCount)
		for pageIndex, page := range block.Pages {
			programmed[pageIndex] = page.Programmed
		}
		binding, err := ftlprotectederaseintent.Bind(
			geometry,
			selection.Sequence,
			selection.Record,
			ftleraseroleevidence.BlockObservation{
				Block: int64(blockIndex), CompletedErases: block.CompletedErases,
				IncompleteErase: true, Programmed: programmed,
			},
		)
		if err != nil {
			return nil, err
		}
		bindings = append(bindings, binding)
	}
	return bindings, nil
}
