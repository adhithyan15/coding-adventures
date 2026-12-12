// Package ftleraseintentselector selects one sequence-admitted committed
// erase-intent observation for an incomplete physical block.
package ftleraseintentselector

import (
	"errors"

	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseintentset "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-set"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
)

var (
	// ErrInvalidTarget reports a negative target block or nonportable generation.
	ErrInvalidTarget = errors.New("erase intent selector: invalid target identity")
	// ErrMissingIntent reports that no admitted intent matches the target identity.
	ErrMissingIntent = errors.New("erase intent selector: no matching intent")
	// ErrAmbiguousIntent reports two or more admitted intents for one target identity.
	ErrAmbiguousIntent = errors.New("erase intent selector: multiple matching intents")
)

// SelectUnique returns the one admitted erase intent whose target block and
// completed-erase generation exactly match the incomplete raw target. The
// caller supplies a sequence-admitted window with duplicate outcomes omitted.
// The returned selection preserves metadata provenance and owns its stale mask.
func SelectUnique(
	targetBlock int64,
	targetCompletedErases uint64,
	accepted []ftlmetadatarecordreader.Observation,
) (ftleraseintentset.Selection, error) {
	if targetBlock < 0 || targetCompletedErases > ftleraseintentrecord.MaxCompletedErases {
		return ftleraseintentset.Selection{}, ErrInvalidTarget
	}

	selectedIndex := -1
	for index, observation := range accepted {
		slot := observation.Slot
		if slot.Family != ftlmetadatarecordslot.EraseIntent {
			continue
		}
		intent := slot.EraseIntent
		if intent.Block != targetBlock || intent.CompletedErases != targetCompletedErases {
			continue
		}
		if selectedIndex >= 0 {
			return ftleraseintentset.Selection{}, ErrAmbiguousIntent
		}
		selectedIndex = index
	}
	if selectedIndex < 0 {
		return ftleraseintentset.Selection{}, ErrMissingIntent
	}

	first := accepted[selectedIndex]
	first.Slot.EraseIntent.Stale = append([]bool(nil), first.Slot.EraseIntent.Stale...)
	return ftleraseintentset.Selection{
		Block: targetBlock, Sequence: first.Slot.EraseIntent.Sequence, Record: first,
	}, nil
}
