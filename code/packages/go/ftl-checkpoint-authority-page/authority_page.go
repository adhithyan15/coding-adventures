// Package ftlcheckpointauthoritypage stores an FTCA authority record in a guarded NAND page.
package ftlcheckpointauthoritypage

import (
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const SlotSize = 53

// Binding contains the current authority and optional predecessor evidence.
// Version-one pages have zero predecessor fields.
type Binding struct {
	Authority             ftlcheckpointbankauthority.Record
	PredecessorGeneration uint64
	PredecessorLeadErases uint64
}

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

// EncodeSuccessorSlot stores one version-two FTCA frame followed by the same
// terminal commit marker used by version one. Refusals return a zero slot.
func EncodeSuccessorSlot(value ftlcheckpointbankauthority.Successor) ([SlotSize]byte, error) {
	var slot [SlotSize]byte
	frame, err := ftlcheckpointbankauthority.EncodeSuccessor(value)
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

// InspectVersioned checks the physical envelope before selecting the v1 or
// v2 codec. Refusals return zero Binding and state; noncommitted pages preserve
// their exact envelope state without decoding payload bytes.
func InspectVersioned(page nandpageprogramcuts.PageState) (Binding, ftlmappingrecordpage.SlotState, error) {
	var zero Binding
	frame, state, err := ftlmappingrecordpage.InspectEnvelope(page)
	if err != nil {
		return zero, 0, err
	}
	if state != ftlmappingrecordpage.Committed {
		return zero, state, nil
	}
	if frame[4] == 2 {
		successor, err := ftlcheckpointbankauthority.DecodeSuccessor(frame[:])
		if err != nil {
			return zero, 0, err
		}
		return Binding{
			Authority:             successor.Authority,
			PredecessorGeneration: successor.PredecessorGeneration,
			PredecessorLeadErases: successor.PredecessorLeadErases,
		}, state, nil
	}
	record, err := ftlcheckpointbankauthority.Decode(frame[:])
	if err != nil {
		return zero, 0, err
	}
	return Binding{Authority: record}, state, nil
}
