// Package ftlcheckpointbankreader reads and binds one checkpoint bank.
package ftlcheckpointbankreader

import (
	"encoding/binary"
	"errors"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatacheckpointfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

var (
	ErrNilReader                  = errors.New("checkpoint bank reader: nil page reader")
	ErrBankMismatch               = errors.New("checkpoint bank reader: authority bank does not match request")
	ErrCheckpointLengthMismatch   = errors.New("checkpoint bank reader: authority checkpoint length does not match header")
	ErrCheckpointChecksumMismatch = errors.New("checkpoint bank reader: authority checkpoint checksum does not match FTLC trailer")
	ErrMixedSequenceMismatch      = errors.New("checkpoint bank reader: authority sequence does not match checkpoint")
)

// ReadPage reads one physical metadata page. Returned byte storage may be
// borrowed and needs to remain stable only until the next ReadPage call.
type ReadPage func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error)

// Candidate contains one authority and the FTLC snapshot it binds.
type Candidate struct {
	Authority  ftlcheckpointbankauthority.Record
	Checkpoint ftlmetadatacheckpointrecord.Record
}

// VersionedCandidate adds checked predecessor-bank evidence to a complete
// checkpoint candidate. The embedded candidate remains the exact version-one
// result exposed by Read.
type VersionedCandidate struct {
	Candidate
	PredecessorGeneration uint64
	PredecessorLeadErases uint64
}

// Read validates and reads only the requested bank. It returns no candidate
// for erased or spent leading fragments or authority pages.
func Read(layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, read ReadPage) (Candidate, bool, error) {
	versioned, found, err := readCandidate(layout, bank, read, false)
	return versioned.Candidate, found, err
}

// ReadVersioned reads and validates one complete checkpoint bank, including
// predecessor evidence when its committed authority uses version two.
func ReadVersioned(layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, read ReadPage) (VersionedCandidate, bool, error) {
	return readCandidate(layout, bank, read, true)
}

func readCandidate(layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, read ReadPage, versioned bool) (VersionedCandidate, bool, error) {
	var zero VersionedCandidate
	minimum := int64(ftlmetadatacheckpointrecord.HeaderSize + ftlmetadatacheckpointrecord.ChecksumSize)
	initial, err := layout.Reserve(bank, minimum, 0)
	if err != nil {
		return zero, false, err
	}
	if read == nil {
		return zero, false, ErrNilReader
	}
	firstPage, err := read(initial.Fragments[0])
	if err != nil {
		return zero, false, err
	}
	firstPayload, firstState, err := ftlmappingrecordpage.InspectEnvelope(firstPage)
	if err != nil {
		return zero, false, err
	}
	if firstState != ftlmappingrecordpage.Committed {
		return zero, false, nil
	}
	// The envelope has validated the exact page width. Preserve the first
	// fragment before invoking the callback for the authority page.
	firstPage.Bytes = append([]byte(nil), firstPage.Bytes...)
	declaredLength, err := ftlmetadatacheckpointrecord.DeclaredLength(firstPayload[:])
	if err != nil {
		return zero, false, err
	}
	reservation, err := layout.Reserve(bank, declaredLength, 0)
	if err != nil {
		return zero, false, err
	}
	page, err := read(reservation.Authority)
	if err != nil {
		return zero, false, err
	}
	var binding ftlcheckpointauthoritypage.Binding
	var authorityState ftlmappingrecordpage.SlotState
	if versioned {
		binding, authorityState, err = ftlcheckpointauthoritypage.InspectVersioned(page)
	} else {
		binding.Authority, authorityState, err = ftlcheckpointauthoritypage.Inspect(page)
	}
	if err != nil {
		return zero, false, err
	}
	if authorityState != ftlmappingrecordpage.Committed {
		return zero, false, nil
	}
	authority := binding.Authority
	if authority.Bank != uint8(bank) {
		return zero, false, ErrBankMismatch
	}
	if int64(authority.CheckpointLength) != declaredLength {
		return zero, false, ErrCheckpointLengthMismatch
	}

	pages := make([]nandpageprogramcuts.PageState, len(reservation.Fragments))
	pages[0] = firstPage
	for index := 1; index < len(reservation.Fragments); index++ {
		pages[index], err = read(reservation.Fragments[index])
		if err != nil {
			return zero, false, err
		}
		if len(pages[index].Bytes) == ftlmetadatacheckpointfragments.SlotSize {
			pages[index].Bytes = append([]byte(nil), pages[index].Bytes...)
		} else {
			// The lower Unpack contract will report its exact width error. Do not
			// retain or copy a malformed callback buffer of untrusted size.
			pages[index].Bytes = nil
		}
	}
	frame, err := ftlmetadatacheckpointfragments.Unpack(declaredLength, pages)
	if err != nil {
		return zero, false, err
	}
	trailer := binary.LittleEndian.Uint32(frame[len(frame)-ftlmetadatacheckpointrecord.ChecksumSize:])
	if trailer != authority.CheckpointChecksum {
		return zero, false, ErrCheckpointChecksumMismatch
	}
	checkpoint, err := ftlmetadatacheckpointrecord.Decode(frame)
	if err != nil {
		return zero, false, err
	}
	sequence := uint64(0)
	if checkpoint.HasLast {
		cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(checkpoint.Last)
		if err != nil {
			return zero, false, err
		}
		sequence, _ = cursor.LastSequence()
	}
	if sequence != authority.MixedSequence {
		return zero, false, ErrMixedSequenceMismatch
	}
	return VersionedCandidate{
		Candidate:             Candidate{Authority: authority, Checkpoint: checkpoint},
		PredecessorGeneration: binding.PredecessorGeneration,
		PredecessorLeadErases: binding.PredecessorLeadErases,
	}, true, nil
}
