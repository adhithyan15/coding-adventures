// Package ftlcheckpointbankpublicationplan composes one guarded checkpoint-bank publication.
package ftlcheckpointbankpublicationplan

import (
	"encoding/binary"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlcheckpointfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
)

// Write is one detached, guarded physical metadata-page payload.
type Write struct {
	Slot    ftlcheckpointlayout.Slot
	Payload [ftlcheckpointfragments.SlotSize]byte
}

// Plan contains fragment writes followed by authority and the reserved suffix.
type Plan struct {
	Writes []Write
	Suffix []ftlcheckpointlayout.Slot
}

// Compose encodes a full snapshot and plans its fragments, final authority and suffix.
// Refusals preserve the exact lower error and return a zero Plan.
func Compose(area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, snapshot ftlcheckpointrecord.Record, suffixSlots int64) (Plan, error) {
	frame, err := ftlcheckpointrecord.Encode(snapshot)
	if err != nil {
		return Plan{}, err
	}
	reservation, err := area.Reserve(bank, int64(len(frame)), suffixSlots)
	if err != nil {
		return Plan{}, err
	}
	fragments, err := ftlcheckpointfragments.Pack(frame)
	if err != nil {
		return Plan{}, err
	}
	sequence := uint64(0)
	if snapshot.HasLast {
		cursor, restoreErr := ftlmetadatareplayorder.RestoreCheckpoint(snapshot.Last)
		if restoreErr != nil {
			return Plan{}, restoreErr
		}
		sequence, _ = cursor.LastSequence()
	}
	authority, err := ftlcheckpointauthoritypage.EncodeSlot(ftlcheckpointbankauthority.Record{
		Bank: uint8(bank), Generation: generation, MixedSequence: sequence,
		CheckpointLength: uint32(len(frame)), CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-ftlcheckpointrecord.ChecksumSize:]),
	})
	if err != nil {
		return Plan{}, err
	}
	writes := make([]Write, 0, len(fragments)+1)
	for index, payload := range fragments {
		writes = append(writes, Write{Slot: reservation.Fragments[index], Payload: payload})
	}
	writes = append(writes, Write{Slot: reservation.Authority, Payload: authority})
	return Plan{Writes: writes, Suffix: append([]ftlcheckpointlayout.Slot(nil), reservation.Suffix...)}, nil
}
