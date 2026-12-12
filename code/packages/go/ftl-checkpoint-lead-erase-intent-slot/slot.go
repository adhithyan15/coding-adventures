// Package ftlcheckpointleaderaseintentslot stores one checkpoint-lead erase
// intent frame and the common NAND terminal commit marker on one physical page.
package ftlcheckpointleaderaseintentslot

import (
	ftlleadintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-lead-erase-intent-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

// SlotSize is the encoded FTLR frame and its terminal commit marker.
const SlotSize = ftlleadintent.FrameSize + 1

// EncodeSlot returns one canonical FTLR frame followed by the existing zero
// commit marker. Codec refusals preserve their exact error and return zero.
func EncodeSlot(record ftlleadintent.Record) ([SlotSize]byte, error) {
	var slot [SlotSize]byte
	frame, err := ftlleadintent.Encode(record)
	if err != nil {
		return slot, err
	}
	copy(slot[:ftlleadintent.FrameSize], frame[:])
	slot[SlotSize-1] = 0
	return slot, nil
}

// Program encodes one FTLR slot and applies exactly the lower deterministic
// NAND page-program transition. Codec errors precede all lower validation.
func Program(
	before nandpageprogramcuts.PageState,
	record ftlleadintent.Record,
	cut nandpageprogramcuts.Cut,
) (nandpageprogramcuts.Outcome, error) {
	payload, err := EncodeSlot(record)
	if err != nil {
		return nandpageprogramcuts.Outcome{}, err
	}
	return nandpageprogramcuts.Apply(SlotSize, before, payload[:], cut)
}

// Inspect classifies one physical envelope before decoding its FTLR frame.
// Noncommitted pages preserve their Erased/Spent state and have zero records.
func Inspect(page nandpageprogramcuts.PageState) (ftlleadintent.Record, ftlmappingrecordpage.SlotState, error) {
	frame, state, err := ftlmappingrecordpage.InspectEnvelope(page)
	if err != nil {
		return ftlleadintent.Record{}, 0, err
	}
	if state != ftlmappingrecordpage.Committed {
		return ftlleadintent.Record{}, state, nil
	}
	record, err := ftlleadintent.Decode(frame[:])
	if err != nil {
		return ftlleadintent.Record{}, 0, err
	}
	return record, ftlmappingrecordpage.Committed, nil
}
