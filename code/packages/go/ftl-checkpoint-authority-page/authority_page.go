// Package ftlcheckpointauthoritypage stores an FTCA authority record in a guarded NAND page.
package ftlcheckpointauthoritypage

import (
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const SlotSize = 53

// EncodeSlot returns one authority frame followed by its terminal commit marker.
func EncodeSlot(record ftlcheckpointbankauthority.Record) ([SlotSize]byte, error) {
	var slot [SlotSize]byte
	frame, err := ftlcheckpointbankauthority.Encode(record)
	if err != nil {
		return slot, err
	}
	copy(slot[:ftlcheckpointbankauthority.FrameSize], frame)
	slot[ftlcheckpointbankauthority.FrameSize] = 0
	return slot, nil
}

// Program applies one exact NAND program cut to the encoded authority slot.
func Program(before nandpageprogramcuts.PageState, record ftlcheckpointbankauthority.Record, cut nandpageprogramcuts.Cut) (nandpageprogramcuts.Outcome, error) {
	slot, err := EncodeSlot(record)
	if err != nil {
		return nandpageprogramcuts.Outcome{}, err
	}
	return nandpageprogramcuts.Apply(SlotSize, before, slot[:], cut)
}

// Inspect classifies the envelope before decoding any committed FTCA bytes.
func Inspect(page nandpageprogramcuts.PageState) (ftlcheckpointbankauthority.Record, ftlmappingrecordpage.SlotState, error) {
	var zero ftlcheckpointbankauthority.Record
	frame, state, err := ftlmappingrecordpage.InspectEnvelope(page)
	if err != nil {
		return zero, 0, err
	}
	if state != ftlmappingrecordpage.Committed {
		return zero, state, nil
	}
	record, err := ftlcheckpointbankauthority.Decode(frame[:])
	if err != nil {
		return zero, 0, err
	}
	return record, state, nil
}
