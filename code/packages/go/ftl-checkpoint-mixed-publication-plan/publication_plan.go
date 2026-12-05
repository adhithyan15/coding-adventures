// Package ftlcheckpointmixedpublicationplan validates a mixed-version checkpoint
// frame before composing its successor bank publication plan.
package ftlcheckpointmixedpublicationplan

import (
	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatamixedcheckpoint "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-mixed-checkpoint"
)

// ComposeSuccessor validates a version-one or version-two checkpoint frame and
// plans its guarded successor publication. Codec refusals precede layout and
// authority validation, and return a zero plan with the exact codec error.
// The caller keeps frame stable through the call.
func ComposeSuccessor(
	area ftlcheckpointlayout.Layout,
	bank ftlcheckpointlayout.Bank,
	generation uint64,
	frame []byte,
	suffixSlots int64,
	predecessor ftlcheckpointbankpublicationplan.Predecessor,
) (ftlcheckpointbankpublicationplan.Plan, error) {
	checkpoint, err := ftlmetadatamixedcheckpoint.Decode(frame)
	if err != nil {
		return ftlcheckpointbankpublicationplan.Plan{}, err
	}
	return ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(
		area,
		bank,
		generation,
		frame,
		checkpoint.MixedSequence,
		suffixSlots,
		predecessor,
	)
}
