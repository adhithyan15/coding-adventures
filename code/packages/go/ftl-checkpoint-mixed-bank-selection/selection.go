// Package ftlcheckpointmixedbankselection selects the newer admitted bank
// across legacy and version-two checkpoint formats.
package ftlcheckpointmixedbankselection

import (
	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlcheckpointbankselection "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-selection"
	ftlcheckpointmixedbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-mixed-bank-reader"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatamixedcheckpoint "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-mixed-checkpoint"
)

// Select reads bank A then bank B, returning the candidate with the greater
// unsigned authority generation after comparing their shared summaries.
// Read and selection refusals return a zero candidate and preserve exact lower
// error identity.
func Select(
	area ftlmetadatacheckpointlayout.Layout,
	read ftlcheckpointbankreader.ReadPage,
) (ftlcheckpointmixedbankreader.Candidate, error) {
	var zero ftlcheckpointmixedbankreader.Candidate

	a, hasA, err := ftlcheckpointmixedbankreader.Read(area, ftlmetadatacheckpointlayout.BankA, read)
	if err != nil {
		return zero, err
	}
	b, hasB, err := ftlcheckpointmixedbankreader.Read(area, ftlmetadatacheckpointlayout.BankB, read)
	if err != nil {
		return zero, err
	}

	bank, err := ftlcheckpointbankselection.Choose(
		summary(a),
		hasA,
		summary(b),
		hasB,
	)
	if err != nil {
		return zero, err
	}
	if bank == ftlmetadatacheckpointlayout.BankA {
		return a, nil
	}
	return b, nil
}

func summary(candidate ftlcheckpointmixedbankreader.Candidate) ftlcheckpointbankselection.Summary {
	logical, physical := candidate.Checkpoint.Legacy.LogicalPages, candidate.Checkpoint.Legacy.PhysicalPages
	if candidate.Checkpoint.Version == ftlmetadatamixedcheckpoint.LeadIntent {
		logical, physical = candidate.Checkpoint.Lead.LogicalPages, candidate.Checkpoint.Lead.PhysicalPages
	}
	return ftlcheckpointbankselection.Summary{
		LogicalPages: logical, PhysicalPages: physical,
		Generation: candidate.Authority.Generation, MixedSequence: candidate.Authority.MixedSequence,
	}
}
