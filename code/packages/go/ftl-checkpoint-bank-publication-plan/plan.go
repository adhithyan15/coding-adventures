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

// Predecessor contains the authority evidence carried by a successor checkpoint.
type Predecessor struct {
	Generation uint64
	LeadErases uint64
}

// Compose encodes a full snapshot and plans its fragments, final authority and suffix.
// Refusals preserve the exact lower error and return a zero Plan.
func Compose(area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, snapshot ftlcheckpointrecord.Record, suffixSlots int64) (Plan, error) {
	return compose(area, bank, generation, snapshot, suffixSlots, nil)
}

// ComposeSuccessor plans a full snapshot with a guarded version-two authority
// that binds its predecessor generation and leading-block erase count.
// Refusals preserve the exact lower error and return a zero Plan.
func ComposeSuccessor(area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, snapshot ftlcheckpointrecord.Record, suffixSlots int64, predecessor Predecessor) (Plan, error) {
	return compose(area, bank, generation, snapshot, suffixSlots, &predecessor)
}

// ComposeFramedSuccessor plans bounded, already-validated checkpoint bytes with
// a version-two authority binding their exact length, trailing checksum, rank,
// and predecessor evidence. The caller keeps frame stable through the call.
func ComposeFramedSuccessor(area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, frame []byte, mixedSequence uint64, suffixSlots int64, predecessor Predecessor) (Plan, error) {
	reservation, err := area.Reserve(bank, int64(len(frame)), suffixSlots)
	if err != nil {
		return Plan{}, err
	}
	fragments, err := ftlcheckpointfragments.PackFrame(frame)
	if err != nil {
		return Plan{}, err
	}
	authorityRecord := authorityForFrame(bank, generation, mixedSequence, frame)
	authority, err := encodeAuthority(authorityRecord, &predecessor)
	if err != nil {
		return Plan{}, err
	}
	return assemblePlan(reservation, fragments, authority), nil
}

func compose(area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, snapshot ftlcheckpointrecord.Record, suffixSlots int64, predecessor *Predecessor) (Plan, error) {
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
	authorityRecord := authorityForFrame(bank, generation, sequence, frame)
	authority, err := encodeAuthority(authorityRecord, predecessor)
	if err != nil {
		return Plan{}, err
	}
	return assemblePlan(reservation, fragments, authority), nil
}

func authorityForFrame(bank ftlcheckpointlayout.Bank, generation, sequence uint64, frame []byte) ftlcheckpointbankauthority.Record {
	return ftlcheckpointbankauthority.Record{
		Bank: uint8(bank), Generation: generation, MixedSequence: sequence,
		CheckpointLength: uint32(len(frame)), CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-ftlcheckpointrecord.ChecksumSize:]),
	}
}

func encodeAuthority(record ftlcheckpointbankauthority.Record, predecessor *Predecessor) ([ftlcheckpointauthoritypage.SlotSize]byte, error) {
	if predecessor == nil {
		return ftlcheckpointauthoritypage.EncodeSlot(record)
	}
	return ftlcheckpointauthoritypage.EncodeSuccessorSlot(ftlcheckpointbankauthority.Successor{
		Authority: record, PredecessorGeneration: predecessor.Generation, PredecessorLeadErases: predecessor.LeadErases,
	})
}

func assemblePlan(reservation ftlcheckpointlayout.Reservation, fragments [][ftlcheckpointfragments.SlotSize]byte, authority [ftlcheckpointauthoritypage.SlotSize]byte) Plan {
	writes := make([]Write, 0, len(fragments)+1)
	for index, payload := range fragments {
		writes = append(writes, Write{Slot: reservation.Fragments[index], Payload: payload})
	}
	writes = append(writes, Write{Slot: reservation.Authority, Payload: authority})
	return Plan{Writes: writes, Suffix: append([]ftlcheckpointlayout.Slot(nil), reservation.Suffix...)}
}
