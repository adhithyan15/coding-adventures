// Package ftlcheckpointmixedbankreader reads one selected checkpoint bank and
// returns its authority-bound typed mixed-version checkpoint.
package ftlcheckpointmixedbankreader

import (
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatamixedcheckpoint "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-mixed-checkpoint"
)

// Candidate contains the authority, predecessor evidence, and typed
// checkpoint admitted from one selected bank.
type Candidate struct {
	Authority             ftlcheckpointbankauthority.Record
	PredecessorGeneration uint64
	PredecessorLeadErases uint64
	Checkpoint            ftlmetadatamixedcheckpoint.Checkpoint
}

// Read admits one bank through the shared physical reader and mixed codec.
// Refusals return the exact lower error and a zero candidate.
func Read(
	layout ftlmetadatacheckpointlayout.Layout,
	bank ftlmetadatacheckpointlayout.Bank,
	read ftlcheckpointbankreader.ReadPage,
) (Candidate, bool, error) {
	frame, found, err := ftlcheckpointbankreader.ReadVersionedFrame(
		layout,
		bank,
		read,
		ftlmetadatamixedcheckpoint.DeclaredLength,
	)
	if err != nil || !found {
		return Candidate{}, false, err
	}
	checkpoint, err := ftlmetadatamixedcheckpoint.Decode(frame.Bytes)
	if err != nil {
		return Candidate{}, false, err
	}
	if checkpoint.MixedSequence != frame.Authority.MixedSequence {
		return Candidate{}, false, ftlcheckpointbankreader.ErrMixedSequenceMismatch
	}
	return Candidate{
		Authority:             frame.Authority,
		PredecessorGeneration: frame.PredecessorGeneration,
		PredecessorLeadErases: frame.PredecessorLeadErases,
		Checkpoint:            checkpoint,
	}, true, nil
}
