// Package ftlcheckpointsuffixrecordslot observes committed FTLM, FTLE, and
// FTLR metadata slots while retaining their exact frame and decoded record.
package ftlcheckpointsuffixrecordslot

import (
	ftlleadintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-lead-erase-intent-record"
	ftlleadintentslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-lead-erase-intent-slot"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const frameSize = 52

// Family identifies which record, if any, a committed slot contains.
type Family uint8

const (
	// NoRecord indicates that the physical envelope is not committed.
	NoRecord Family = iota
	// Mapping identifies a decoded FTLM mapping record.
	Mapping
	// DataEraseIntent identifies a decoded FTLE data erase intent.
	DataEraseIntent
	// LeadEraseIntent identifies a decoded FTLR checkpoint-lead erase intent.
	LeadEraseIntent
)

// Observation contains the physical envelope state and at most one selected
// record. Frame and retained role masks are detached from the input page.
type Observation struct {
	State       ftlmappingrecordpage.SlotState
	Family      Family
	Frame       [frameSize]byte
	Mapping     ftlmappingrecord.Record
	EraseIntent ftleraseroleevidence.RetainedIntent
	LeadIntent  ftlleadintent.Record
}

// Inspect observes one physical metadata slot. The legacy inspector owns the
// existing FTLM/FTLE envelope and codec behavior. FTLR fallback is attempted
// only for its exact unknown-family refusal after the committed envelope has
// been admitted.
func Inspect(page nandpageprogramcuts.PageState) (Observation, error) {
	legacy, err := ftlmetadatarecordslot.Inspect(page)
	if err == nil {
		observation := Observation{State: legacy.State}
		if legacy.State != ftlmappingrecordpage.Committed {
			return observation, nil
		}
		copy(observation.Frame[:], page.Bytes[:frameSize])
		if legacy.Family == ftlmetadatarecordslot.Mapping {
			observation.Family = Mapping
			observation.Mapping = legacy.Mapping
		} else {
			observation.Family = DataEraseIntent
			observation.EraseIntent = legacy.EraseIntent
		}
		return observation, nil
	}
	if err != ftlmetadatarecordslot.ErrUnknownFamily || string(page.Bytes[:4]) != "FTLR" {
		return Observation{}, err
	}

	lead, state, leadErr := ftlleadintentslot.Inspect(page)
	if leadErr != nil {
		return Observation{}, leadErr
	}
	observation := Observation{State: state, Family: LeadEraseIntent, LeadIntent: lead}
	copy(observation.Frame[:], page.Bytes[:frameSize])
	return observation, nil
}
