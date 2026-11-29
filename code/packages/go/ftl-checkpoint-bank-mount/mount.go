// Package ftlcheckpointbankmount mounts the selected checkpoint and replays its mapping suffix.
package ftlcheckpointbankmount

import (
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlcheckpointbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-selection"
	ftlcheckpointsuffixscan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-suffix-scan"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
)

// State is the selected bank, replay cursor, mapping owners and next log slot,
// with the exact last mixed record and newly accepted suffix erase intents.
type State struct {
	Authority                   ftlcheckpointbankauthority.Record
	LogicalPages, PhysicalPages int64
	Cursor                      ftlmetadatareplayorder.Cursor
	Owners                      []ftlmappingreplayowners.Owner
	HasLast                     bool
	Last                        ftlmetadatarecordslot.Observation
	SuffixIntents               []ftleraseroleevidence.RetainedIntent
	Next                        ftlcheckpointlayout.Slot
	HasNext                     bool
}

// Mount selects one durable checkpoint and replays only its suffix. Refusals
// preserve the exact lower error and return the zero State.
func Mount(plan ftlcheckpointlayout.Layout, read ftlcheckpointbankreader.ReadPage) (State, error) {
	var zero State
	candidate, err := ftlcheckpointbankselection.Select(plan, read)
	if err != nil {
		return zero, err
	}
	cursor := ftlmetadatareplayorder.Cursor{}
	if candidate.Checkpoint.HasLast {
		cursor, err = ftlmetadatareplayorder.RestoreCheckpoint(candidate.Checkpoint.Last)
		if err != nil {
			return zero, err
		}
	}
	bank := ftlcheckpointlayout.Bank(candidate.Authority.Bank)
	suffix, err := ftlcheckpointsuffixscan.Scan(plan, bank, int64(candidate.Authority.CheckpointLength), cursor, read)
	if err != nil {
		return zero, err
	}
	hasLast := candidate.Checkpoint.HasLast
	last := candidate.Checkpoint.Last
	var suffixIntents []ftleraseroleevidence.RetainedIntent
	watermark, _ := cursor.LastSequence()
	mappings := make([]ftlmappingrecord.Record, 0, len(suffix.Accepted))
	for _, observation := range suffix.Accepted {
		hasLast = true
		last = observation
		if observation.Family == ftlmetadatarecordslot.Mapping {
			mappings = append(mappings, observation.Mapping)
		} else if observation.Family == ftlmetadatarecordslot.EraseIntent {
			suffixIntents = append(suffixIntents, detachIntent(observation.EraseIntent))
		}
	}
	owners, err := ftlmappingreplayowners.ReplayMappingSuffix(
		candidate.Checkpoint.LogicalPages,
		candidate.Checkpoint.PhysicalPages,
		watermark,
		candidate.Checkpoint.Owners,
		mappings,
	)
	if err != nil {
		return zero, err
	}
	return State{
		Authority:     candidate.Authority,
		LogicalPages:  candidate.Checkpoint.LogicalPages,
		PhysicalPages: candidate.Checkpoint.PhysicalPages,
		Cursor:        suffix.Cursor,
		Owners:        owners,
		HasLast:       hasLast,
		Last:          detachObservation(last),
		SuffixIntents: suffixIntents,
		Next:          suffix.Next,
		HasNext:       suffix.HasNext,
	}, nil
}

func detachObservation(observation ftlmetadatarecordslot.Observation) ftlmetadatarecordslot.Observation {
	if observation.Family == ftlmetadatarecordslot.EraseIntent {
		observation.EraseIntent = detachIntent(observation.EraseIntent)
	}
	return observation
}

func detachIntent(intent ftleraseroleevidence.RetainedIntent) ftleraseroleevidence.RetainedIntent {
	intent.Stale = append([]bool(nil), intent.Stale...)
	return intent
}
