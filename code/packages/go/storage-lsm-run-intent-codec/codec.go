// Package storagelsmrunintentcodec wraps a complete typed run-operation
// transcript in one bounded DBRF frame. It does not perform semantic replay
// or durable journal I/O.
package storagelsmrunintentcodec

import (
	"encoding/binary"
	"errors"

	storagelsmrunintentreplay "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-replay"
	storagerecordframe "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
)

const (
	// MaxEncodedBytes is the DBRF maximum, including 16 bytes of outer framing
	// overhead: its 12-byte header and four-byte checksum trailer.
	MaxEncodedBytes uint64 = 65_536
	// MaxEvents is the largest complete transcript that fits one DBRF frame.
	MaxEvents uint64 = 2_047
	// EmptyTranscriptBytes includes the DBRF envelope and 16-byte inner header.
	EmptyTranscriptBytes = 32

	outerOverhead        = 16
	innerHeaderBytes     = 16
	eventRecordBytes     = 32
	innerPayloadLimit    = 65_520
	transcriptVersion    = uint16(1)
	transcriptInnerMagic = "DBRI"
)

var (
	ErrByteLimit        = errors.New("LSM run intent codec: encoded byte limit exceeded")
	ErrEventLimit       = errors.New("LSM run intent codec: event limit exceeded")
	ErrOperationLimit   = errors.New("LSM run intent codec: operation limit exceeded")
	ErrTranscriptHeader = errors.New("LSM run intent codec: inner transcript header is truncated")
	ErrTranscriptMagic  = errors.New("LSM run intent codec: inner transcript magic is invalid")
	ErrSchemaVersion    = errors.New("LSM run intent codec: inner schema version is unsupported")
	ErrHeaderReserved   = errors.New("LSM run intent codec: inner header reserved bytes are nonzero")
	ErrTranscriptLength = errors.New("LSM run intent codec: event count does not match payload length")
	ErrEventPhase       = errors.New("LSM run intent codec: event phase is invalid")
	ErrEventKind        = errors.New("LSM run intent codec: operation kind is invalid")
	ErrEventOutcome     = errors.New("LSM run intent codec: outcome is invalid for the event")
	ErrEventReserved    = errors.New("LSM run intent codec: event reserved bytes are nonzero")
	ErrEventIdentity    = errors.New("LSM run intent codec: identity fields must be nonzero")
)

// Limits bound a complete encoded frame, inner event records, and Intent
// records. Each is a strict cap. Zero event/operation caps admit an empty
// transcript; MaxBytes must be at least EmptyTranscriptBytes for that frame.
type Limits struct {
	MaxBytes      uint64
	MaxEvents     uint64
	MaxOperations uint64
}

// EncodeTranscript validates and encodes one complete transcript into one
// DBRF v1 frame. Event and operation caps and the exact encoded size are
// admitted before payload or output allocation. Input must remain stable for
// this call. The event sequence is checked for wire shape, not replay order.
func EncodeTranscript(events []storagelsmrunintentreplay.Event, limits Limits) ([]byte, error) {
	count := uint64(len(events))
	if count > MaxEvents || count > limits.MaxEvents {
		return nil, ErrEventLimit
	}

	operations := uint64(0)
	for _, event := range events {
		if event.Phase == storagelsmrunintentreplay.PhaseIntent {
			operations++
		}
	}
	if operations > limits.MaxOperations {
		return nil, ErrOperationLimit
	}

	encodedSize := uint64(outerOverhead + innerHeaderBytes)
	encodedSize += count * eventRecordBytes
	if encodedSize > MaxEncodedBytes || encodedSize-outerOverhead > innerPayloadLimit {
		return nil, ErrEventLimit
	}
	if encodedSize > limits.MaxBytes {
		return nil, ErrByteLimit
	}
	for _, event := range events {
		if err := validateEvent(event); err != nil {
			return nil, err
		}
	}

	payload := make([]byte, int(encodedSize-outerOverhead))
	copy(payload[:4], transcriptInnerMagic)
	binary.LittleEndian.PutUint16(payload[4:6], transcriptVersion)
	binary.LittleEndian.PutUint32(payload[8:12], uint32(count))
	for index, event := range events {
		encodeEvent(payload[innerHeaderBytes+index*eventRecordBytes:], event)
	}
	return storagerecordframe.Encode(payload)
}

// DecodeTranscript accepts exactly one DBRF frame and returns detached typed
// events. The total byte cap is checked before DBRF makes its bounded payload
// copy; inner count and intent caps are checked before allocating the output
// event slice. Any error returns nil events, never a valid prefix.
func DecodeTranscript(frame []byte, limits Limits) ([]storagelsmrunintentreplay.Event, error) {
	if uint64(len(frame)) > limits.MaxBytes {
		return nil, ErrByteLimit
	}
	payload, err := storagerecordframe.Decode(frame)
	if err != nil {
		return nil, err
	}
	if len(payload) < innerHeaderBytes {
		return nil, ErrTranscriptHeader
	}
	if string(payload[:4]) != transcriptInnerMagic {
		return nil, ErrTranscriptMagic
	}
	if binary.LittleEndian.Uint16(payload[4:6]) != transcriptVersion {
		return nil, ErrSchemaVersion
	}
	if payload[6] != 0 || payload[7] != 0 || payload[12] != 0 || payload[13] != 0 || payload[14] != 0 || payload[15] != 0 {
		return nil, ErrHeaderReserved
	}
	count := uint64(binary.LittleEndian.Uint32(payload[8:12]))
	if count > MaxEvents || count > limits.MaxEvents {
		return nil, ErrEventLimit
	}
	expectedPayloadSize := uint64(innerHeaderBytes) + count*eventRecordBytes
	if expectedPayloadSize != uint64(len(payload)) {
		return nil, ErrTranscriptLength
	}

	// The fixed records are bounded by DBRF and the count cap. Count raw Intent
	// tags before allocating results; semantic validity is checked in the pass
	// below and replay ordering belongs to the separate replay package.
	operations := uint64(0)
	for index := uint64(0); index < count; index++ {
		recordOffset := uint64(innerHeaderBytes) + index*eventRecordBytes
		if payload[recordOffset] == byte(storagelsmrunintentreplay.PhaseIntent) {
			operations++
		}
	}
	if operations > limits.MaxOperations {
		return nil, ErrOperationLimit
	}

	events := make([]storagelsmrunintentreplay.Event, int(count))
	for index := range events {
		recordOffset := innerHeaderBytes + index*eventRecordBytes
		event, err := decodeEvent(payload[recordOffset : recordOffset+eventRecordBytes])
		if err != nil {
			return nil, err
		}
		if err := validateEvent(event); err != nil {
			return nil, err
		}
		events[index] = event
	}
	return events, nil
}

func validateEvent(event storagelsmrunintentreplay.Event) error {
	if event.NamespaceToken == 0 || event.RunID == 0 || event.OperationID == 0 {
		return ErrEventIdentity
	}
	if event.Kind != storagelsmrunintentreplay.OperationCreate && event.Kind != storagelsmrunintentreplay.OperationCleanup {
		return ErrEventKind
	}
	switch event.Phase {
	case storagelsmrunintentreplay.PhaseIntent, storagelsmrunintentreplay.PhaseFinalizeUnknown:
		if event.Outcome != storagelsmrunintentreplay.OutcomeUnknown {
			return ErrEventOutcome
		}
	case storagelsmrunintentreplay.PhaseResult:
		if event.Kind == storagelsmrunintentreplay.OperationCreate {
			if event.Outcome != storagelsmrunintentreplay.OutcomeUnknown && event.Outcome != storagelsmrunintentreplay.OutcomeCreated && event.Outcome != storagelsmrunintentreplay.OutcomeNoEffect {
				return ErrEventOutcome
			}
		} else if event.Outcome != storagelsmrunintentreplay.OutcomeUnknown && event.Outcome != storagelsmrunintentreplay.OutcomeAcknowledged && event.Outcome != storagelsmrunintentreplay.OutcomeRefused && event.Outcome != storagelsmrunintentreplay.OutcomeUncertain {
			return ErrEventOutcome
		}
	default:
		return ErrEventPhase
	}
	return nil
}

func encodeEvent(destination []byte, event storagelsmrunintentreplay.Event) {
	destination[0] = byte(event.Phase)
	destination[1] = byte(event.Kind)
	destination[2] = byte(event.Outcome)
	binary.LittleEndian.PutUint64(destination[4:12], event.NamespaceToken)
	binary.LittleEndian.PutUint64(destination[12:20], event.RunID)
	binary.LittleEndian.PutUint64(destination[20:28], event.OperationID)
}

func decodeEvent(source []byte) (storagelsmrunintentreplay.Event, error) {
	if source[3] != 0 || source[28] != 0 || source[29] != 0 || source[30] != 0 || source[31] != 0 {
		return storagelsmrunintentreplay.Event{}, ErrEventReserved
	}
	return storagelsmrunintentreplay.Event{
		Phase:          storagelsmrunintentreplay.Phase(source[0]),
		Kind:           storagelsmrunintentreplay.OperationKind(source[1]),
		Outcome:        storagelsmrunintentreplay.Outcome(source[2]),
		NamespaceToken: binary.LittleEndian.Uint64(source[4:12]),
		RunID:          binary.LittleEndian.Uint64(source[12:20]),
		OperationID:    binary.LittleEndian.Uint64(source[20:28]),
	}, nil
}
