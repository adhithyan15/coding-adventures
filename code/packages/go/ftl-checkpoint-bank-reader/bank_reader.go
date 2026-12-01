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
	ErrNilDeclaredLength          = errors.New("checkpoint bank reader: nil FTLC length declaration")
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

// VersionedFrame contains the versioned authority and detached raw FTLC bytes.
// The caller-selected codec owns embedded version, checksum, and record checks.
type VersionedFrame struct {
	Authority             ftlcheckpointbankauthority.Record
	PredecessorGeneration uint64
	PredecessorLeadErases uint64
	Bytes                 []byte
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

// ReadVersionedFrame reads one selected bank through its versioned authority
// and returns the exact detached FTLC frame bytes without decoding that frame.
// The declaration callback receives a detached copy of the first fragment's
// payload and is called once after the first committed fragment is observed.
func ReadVersionedFrame(
	layout ftlmetadatacheckpointlayout.Layout,
	bank ftlmetadatacheckpointlayout.Bank,
	read ReadPage,
	declaredLength func([]byte) (int64, error),
) (VersionedFrame, bool, error) {
	binding, frame, found, err := readBoundFrame(
		layout, bank, read, declaredLength, true, ftlmetadatacheckpointfragments.UnpackFrame,
	)
	if err != nil || !found {
		return VersionedFrame{}, false, err
	}
	return VersionedFrame{
		Authority:             binding.Authority,
		PredecessorGeneration: binding.PredecessorGeneration,
		PredecessorLeadErases: binding.PredecessorLeadErases,
		Bytes:                 frame,
	}, true, nil
}

func readCandidate(layout ftlmetadatacheckpointlayout.Layout, bank ftlmetadatacheckpointlayout.Bank, read ReadPage, versioned bool) (VersionedCandidate, bool, error) {
	var zero VersionedCandidate
	binding, frame, found, err := readBoundFrame(
		layout,
		bank,
		read,
		ftlmetadatacheckpointrecord.DeclaredLength,
		versioned,
		ftlmetadatacheckpointfragments.Unpack,
	)
	if err != nil || !found {
		return zero, false, err
	}
	checkpoint, err := ftlmetadatacheckpointrecord.Decode(frame)
	if err != nil {
		return zero, false, err
	}
	authority := binding.Authority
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

func readBoundFrame(
	layout ftlmetadatacheckpointlayout.Layout,
	bank ftlmetadatacheckpointlayout.Bank,
	read ReadPage,
	declaredLength func([]byte) (int64, error),
	versioned bool,
	unpack func(int64, []nandpageprogramcuts.PageState) ([]byte, error),
) (ftlcheckpointauthoritypage.Binding, []byte, bool, error) {
	var zero ftlcheckpointauthoritypage.Binding
	minimum := int64(ftlmetadatacheckpointrecord.HeaderSize + ftlmetadatacheckpointrecord.ChecksumSize)
	initial, err := layout.Reserve(bank, minimum, 0)
	if err != nil {
		return zero, nil, false, err
	}
	if read == nil {
		return zero, nil, false, ErrNilReader
	}
	if declaredLength == nil {
		return zero, nil, false, ErrNilDeclaredLength
	}
	firstPage, err := read(initial.Fragments[0])
	if err != nil {
		return zero, nil, false, err
	}
	firstPayload, firstState, err := ftlmappingrecordpage.InspectEnvelope(firstPage)
	if err != nil {
		return zero, nil, false, err
	}
	if firstState != ftlmappingrecordpage.Committed {
		return zero, nil, false, nil
	}
	// Preserve the first fragment while subsequent reads reuse their buffers.
	firstPage.Bytes = append([]byte(nil), firstPage.Bytes...)
	declared, err := declaredLength(firstPayload[:])
	if err != nil {
		return zero, nil, false, err
	}
	reservation, err := layout.Reserve(bank, declared, 0)
	if err != nil {
		return zero, nil, false, err
	}
	page, err := read(reservation.Authority)
	if err != nil {
		return zero, nil, false, err
	}
	var binding ftlcheckpointauthoritypage.Binding
	var authorityState ftlmappingrecordpage.SlotState
	if versioned {
		binding, authorityState, err = ftlcheckpointauthoritypage.InspectVersioned(page)
	} else {
		binding.Authority, authorityState, err = ftlcheckpointauthoritypage.Inspect(page)
	}
	if err != nil {
		return zero, nil, false, err
	}
	if authorityState != ftlmappingrecordpage.Committed {
		return zero, nil, false, nil
	}
	if binding.Authority.Bank != uint8(bank) {
		return zero, nil, false, ErrBankMismatch
	}
	if int64(binding.Authority.CheckpointLength) != declared {
		return zero, nil, false, ErrCheckpointLengthMismatch
	}

	pages := make([]nandpageprogramcuts.PageState, len(reservation.Fragments))
	pages[0] = firstPage
	for index := 1; index < len(reservation.Fragments); index++ {
		pages[index], err = read(reservation.Fragments[index])
		if err != nil {
			return zero, nil, false, err
		}
		if len(pages[index].Bytes) == ftlmetadatacheckpointfragments.SlotSize {
			pages[index].Bytes = append([]byte(nil), pages[index].Bytes...)
		} else {
			// The fragment validator reports the exact width error without
			// retaining or copying an untrusted callback buffer.
			pages[index].Bytes = nil
		}
	}
	frame, err := unpack(declared, pages)
	if err != nil {
		return zero, nil, false, err
	}
	trailer := binary.LittleEndian.Uint32(frame[len(frame)-ftlmetadatacheckpointrecord.ChecksumSize:])
	if trailer != binding.Authority.CheckpointChecksum {
		return zero, nil, false, ErrCheckpointChecksumMismatch
	}
	return binding, frame, true, nil
}
