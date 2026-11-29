// Package ftlmappingrecordpage places one portable mapping record on one NAND page.
package ftlmappingrecordpage

import (
	"errors"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const pageSize = ftlmappingrecord.FrameSize + 1

// EncodeSlot returns one canonical record frame followed by its zero commit
// marker. The returned array is caller-owned and every refusal returns zeros.
func EncodeSlot(record ftlmappingrecord.Record) ([ftlmappingrecord.FrameSize + 1]byte, error) {
	var payload [ftlmappingrecord.FrameSize + 1]byte
	frame, err := ftlmappingrecord.Encode(record)
	if err != nil {
		return payload, err
	}
	copy(payload[:ftlmappingrecord.FrameSize], frame[:])
	payload[ftlmappingrecord.FrameSize] = 0
	return payload, nil
}

// SlotState classifies one isolated metadata page during recovery.
type SlotState uint8

const (
	Erased SlotState = iota
	Spent
	Committed
)

// ErrCommitMarker reports a terminal marker other than erased or committed.
var ErrCommitMarker = errors.New("mapping record page: invalid commit marker")

// Program encodes one record, appends its terminal commit byte, and applies a
// deterministic page-program cut. All lower-layer errors are forwarded.
func Program(
	before nandpageprogramcuts.PageState,
	record ftlmappingrecord.Record,
	cut nandpageprogramcuts.Cut,
) (nandpageprogramcuts.Outcome, error) {
	payload, err := EncodeSlot(record)
	if err != nil {
		return nandpageprogramcuts.Outcome{}, err
	}
	return nandpageprogramcuts.Apply(pageSize, before, payload[:], cut)
}

// InspectEnvelope classifies the physical page before decoding its 52-byte
// frame. Only a committed envelope returns a detached frame.
func InspectEnvelope(page nandpageprogramcuts.PageState) ([ftlmappingrecord.FrameSize]byte, SlotState, error) {
	var zero [ftlmappingrecord.FrameSize]byte
	if len(page.Bytes) != pageSize || (!page.Programmed && !allErased(page.Bytes)) {
		return zero, 0, nandpageprogramcuts.ErrInvalidPageState
	}
	if !page.Programmed {
		return zero, Erased, nil
	}
	terminal := page.Bytes[ftlmappingrecord.FrameSize]
	if terminal == 0xff {
		return zero, Spent, nil
	}
	if terminal != 0 {
		return zero, 0, ErrCommitMarker
	}
	var frame [ftlmappingrecord.FrameSize]byte
	copy(frame[:], page.Bytes[:ftlmappingrecord.FrameSize])
	return frame, Committed, nil
}

// Inspect classifies one metadata page and decodes only a committed frame.
func Inspect(page nandpageprogramcuts.PageState) (ftlmappingrecord.Record, SlotState, error) {
	frame, state, err := InspectEnvelope(page)
	if err != nil {
		return ftlmappingrecord.Record{}, state, err
	}
	if state != Committed {
		return ftlmappingrecord.Record{}, state, nil
	}
	record, err := ftlmappingrecord.Decode(frame[:])
	if err != nil {
		return ftlmappingrecord.Record{}, 0, err
	}
	return record, state, nil
}

func allErased(bytes []byte) bool {
	for _, value := range bytes {
		if value != 0xff {
			return false
		}
	}
	return true
}
