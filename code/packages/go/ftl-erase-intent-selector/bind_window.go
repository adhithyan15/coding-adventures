package ftleraseintentselector

import (
	"errors"

	ftleraseintentset "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-set"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlprotectederaseintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
)

// ErrFutureIntentGeneration reports a durable record that claims a generation
// newer than the current physical block image.
var ErrFutureIntentGeneration = errors.New("erase intent selector: future target generation")

// BindWindow selects and binds the current erase intent for every incomplete
// block in a terminal physical image. Accepted observations are inspected in
// order, while successful bindings are returned by target block ordinal.
func BindWindow(
	geometry ftleraseroleevidence.Geometry,
	blocks []nandblockerasecuts.Block,
	accepted []ftlmetadatarecordreader.Observation,
) ([]ftlprotectederaseintent.Binding, error) {
	if err := ftleraseroleevidence.ValidateGeometry(geometry); err != nil {
		return nil, err
	}
	if len(blocks) != int(geometry.BlockCount) {
		return nil, ftleraseintentset.ErrBlockCountMismatch
	}

	for _, observation := range accepted {
		if observation.Slot.Family != ftlmetadatarecordslot.EraseIntent {
			continue
		}
		intent := observation.Slot.EraseIntent
		if intent.Block < 0 || intent.Block >= geometry.BlockCount {
			return nil, ErrInvalidTarget
		}
		if intent.CompletedErases > blocks[int(intent.Block)].CompletedErases {
			return nil, ErrFutureIntentGeneration
		}
	}

	selections := make([]ftleraseintentset.Selection, 0, len(blocks))
	for blockIndex, block := range blocks {
		if !block.IncompleteErase {
			continue
		}
		selection, err := SelectUnique(int64(blockIndex), block.CompletedErases, accepted)
		if err != nil {
			return nil, err
		}
		selections = append(selections, selection)
	}
	return ftleraseintentset.BindSelectedSet(geometry, blocks, selections)
}
