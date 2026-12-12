// Package ftlcheckpointmixedpublish validates and programs one mixed-version checkpoint successor.
package ftlcheckpointmixedpublish

import (
	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointbankpublish "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publish"
	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatamixedcheckpoint "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-mixed-checkpoint"
)

// PublishSuccessor validates frame, then publishes it with the codec's exact
// mixed sequence. The caller holds exclusive media access and keeps frame
// stable for the duration of the operation.
func PublishSuccessor(
	area ftlmetadatacheckpointlayout.Layout,
	bank ftlmetadatacheckpointlayout.Bank,
	generation uint64,
	frame []byte,
	suffixSlots int64,
	predecessor ftlcheckpointbankpublicationplan.Predecessor,
	read ftlcheckpointbankreader.ReadPage,
	program ftlcheckpointbankpublish.ProgramPage,
) (ftlcheckpointbankpublish.Receipt, error) {
	checkpoint, err := ftlmetadatamixedcheckpoint.Decode(frame)
	if err != nil {
		return ftlcheckpointbankpublish.Receipt{}, err
	}
	return ftlcheckpointbankpublish.PublishFramedSuccessor(
		area,
		bank,
		generation,
		frame,
		checkpoint.MixedSequence,
		suffixSlots,
		predecessor,
		read,
		program,
	)
}
