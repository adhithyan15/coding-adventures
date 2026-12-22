package storagelsmrunintentcodec

import (
	"encoding/binary"
	"errors"
	"hash/crc32"
	"reflect"
	"testing"

	crc "github.com/adhithyan15/coding-adventures/code/packages/go/storage-crc32c"
	replay "github.com/adhithyan15/coding-adventures/code/packages/go/storage-lsm-run-intent-replay"
	frame "github.com/adhithyan15/coding-adventures/code/packages/go/storage-record-frame"
)

var standardCastagnoli = crc32.MakeTable(crc32.Castagnoli)

func standardFrame(payload []byte) []byte {
	result := make([]byte, 12+len(payload)+4)
	copy(result[:4], "DBRF")
	result[4] = 1
	binary.LittleEndian.PutUint32(result[8:12], uint32(len(payload)))
	copy(result[12:], payload)
	binary.LittleEndian.PutUint32(result[12+len(payload):], crc32.Checksum(result[:12+len(payload)], standardCastagnoli))
	return result
}

func defaultLimits() Limits {
	return Limits{MaxBytes: MaxEncodedBytes, MaxEvents: MaxEvents, MaxOperations: MaxEvents}
}

func sampleTranscript() []replay.Event {
	intent := replay.Event{Phase: replay.PhaseIntent, Kind: replay.OperationCreate, NamespaceToken: 7, RunID: 1, OperationID: 1}
	result := intent
	result.Phase, result.Outcome = replay.PhaseResult, replay.OutcomeCreated
	cleanup := replay.Event{Phase: replay.PhaseIntent, Kind: replay.OperationCleanup, NamespaceToken: 7, RunID: 1, OperationID: 2}
	cleanupResult := cleanup
	cleanupResult.Phase, cleanupResult.Outcome = replay.PhaseResult, replay.OutcomeUncertain
	return []replay.Event{intent, result, cleanup, cleanupResult}
}

func TestEncodeMatchesIndependentVector(t *testing.T) {
	var payload = make([]byte, 16+2*32)
	copy(payload[:4], "DBRI")
	binary.LittleEndian.PutUint16(payload[4:6], 1)
	binary.LittleEndian.PutUint32(payload[8:12], 2)
	// Intent create (namespace 7, run 1, operation 1).
	payload[16], payload[17] = 1, 1
	binary.LittleEndian.PutUint64(payload[20:28], 7)
	binary.LittleEndian.PutUint64(payload[28:36], 1)
	binary.LittleEndian.PutUint64(payload[36:44], 1)
	// Matching Created result.
	payload[48], payload[49], payload[50] = 2, 1, 1
	binary.LittleEndian.PutUint64(payload[52:60], 7)
	binary.LittleEndian.PutUint64(payload[60:68], 1)
	binary.LittleEndian.PutUint64(payload[68:76], 1)
	want := standardFrame(payload)
	got, err := EncodeTranscript(sampleTranscript()[:2], defaultLimits())
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("encoded vector differs\n got %x\nwant %x", got, want)
	}
	if crc.Checksum(got[:len(got)-4]) != binary.LittleEndian.Uint32(got[len(got)-4:]) {
		t.Fatal("standard CRC-32C disagrees")
	}
}

func TestRoundTripEmptyAndTranscriptDetached(t *testing.T) {
	empty, err := EncodeTranscript(nil, Limits{MaxBytes: EmptyTranscriptBytes})
	if err != nil {
		t.Fatal(err)
	}
	if len(empty) != EmptyTranscriptBytes {
		t.Fatalf("empty frame length=%d", len(empty))
	}
	decodedEmpty, err := DecodeTranscript(empty, Limits{MaxBytes: EmptyTranscriptBytes})
	if err != nil || decodedEmpty == nil || len(decodedEmpty) != 0 {
		t.Fatalf("empty decode=%#v, %v", decodedEmpty, err)
	}

	events := sampleTranscript()
	encoded, err := EncodeTranscript(events, defaultLimits())
	if err != nil {
		t.Fatal(err)
	}
	got, err := DecodeTranscript(encoded, defaultLimits())
	if err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(got, events) {
		t.Fatalf("round trip=%#v want %#v", got, events)
	}
	got[0].RunID = 88
	events[0].RunID = 99
	again, err := DecodeTranscript(encoded, defaultLimits())
	if err != nil || again[0].RunID != 1 {
		t.Fatalf("decoded values alias input/output: %#v, %v", again, err)
	}
	encoded[0] = 0
	if _, err := DecodeTranscript(encoded, defaultLimits()); err == nil {
		t.Fatal("input mutation was not observed")
	}
}

func TestCanonicalOutcomeMatrix(t *testing.T) {
	events := []replay.Event{
		{Phase: replay.PhaseIntent, Kind: replay.OperationCreate, NamespaceToken: 1, RunID: 1, OperationID: 1},
		{Phase: replay.PhaseResult, Kind: replay.OperationCreate, Outcome: replay.OutcomeUnknown, NamespaceToken: 1, RunID: 1, OperationID: 1},
		{Phase: replay.PhaseResult, Kind: replay.OperationCreate, Outcome: replay.OutcomeCreated, NamespaceToken: 1, RunID: 1, OperationID: 1},
		{Phase: replay.PhaseResult, Kind: replay.OperationCreate, Outcome: replay.OutcomeNoEffect, NamespaceToken: 1, RunID: 1, OperationID: 1},
		{Phase: replay.PhaseIntent, Kind: replay.OperationCleanup, NamespaceToken: 1, RunID: 1, OperationID: 2},
		{Phase: replay.PhaseResult, Kind: replay.OperationCleanup, Outcome: replay.OutcomeUnknown, NamespaceToken: 1, RunID: 1, OperationID: 2},
		{Phase: replay.PhaseResult, Kind: replay.OperationCleanup, Outcome: replay.OutcomeAcknowledged, NamespaceToken: 1, RunID: 1, OperationID: 2},
		{Phase: replay.PhaseResult, Kind: replay.OperationCleanup, Outcome: replay.OutcomeRefused, NamespaceToken: 1, RunID: 1, OperationID: 2},
		{Phase: replay.PhaseResult, Kind: replay.OperationCleanup, Outcome: replay.OutcomeUncertain, NamespaceToken: 1, RunID: 1, OperationID: 2},
		{Phase: replay.PhaseFinalizeUnknown, Kind: replay.OperationCreate, NamespaceToken: 1, RunID: 2, OperationID: 3},
		{Phase: replay.PhaseFinalizeUnknown, Kind: replay.OperationCleanup, NamespaceToken: 1, RunID: 1, OperationID: 4},
	}
	frame, err := EncodeTranscript(events, defaultLimits())
	if err != nil {
		t.Fatal(err)
	}
	got, err := DecodeTranscript(frame, defaultLimits())
	if err != nil || !reflect.DeepEqual(got, events) {
		t.Fatalf("canonical matrix decode=(%#v,%v)", got, err)
	}
}

func TestMaximumAndLimitRefusalsAreAtomic(t *testing.T) {
	max := make([]replay.Event, MaxEvents)
	for index := range max {
		max[index] = replay.Event{Phase: replay.PhaseIntent, Kind: replay.OperationCreate, NamespaceToken: 1, RunID: uint64(index + 1), OperationID: uint64(index + 1)}
	}
	encoded, err := EncodeTranscript(max, defaultLimits())
	if err != nil || len(encoded) != int(MaxEncodedBytes) {
		t.Fatalf("max encode bytes=%d err=%v", len(encoded), err)
	}
	got, err := DecodeTranscript(encoded, defaultLimits())
	if err != nil || len(got) != len(max) {
		t.Fatalf("max decode count=%d err=%v", len(got), err)
	}
	for _, tc := range []struct {
		name   string
		lim    Limits
		events []replay.Event
		want   error
	}{
		{"zero-bytes", Limits{MaxEvents: 1, MaxOperations: 1}, sampleTranscript()[:1], ErrByteLimit},
		{"one-under-bytes", Limits{MaxBytes: EmptyTranscriptBytes - 1}, nil, ErrByteLimit},
		{"zero-events", Limits{MaxBytes: MaxEncodedBytes}, sampleTranscript()[:1], ErrEventLimit},
		{"zero-operations", Limits{MaxBytes: MaxEncodedBytes, MaxEvents: 1}, sampleTranscript()[:1], ErrOperationLimit},
		{"event-cap", Limits{MaxBytes: MaxEncodedBytes, MaxEvents: 1, MaxOperations: 1}, sampleTranscript()[:2], ErrEventLimit},
		{"operation-cap", Limits{MaxBytes: MaxEncodedBytes, MaxEvents: 4, MaxOperations: 1}, sampleTranscript(), ErrOperationLimit},
	} {
		t.Run(tc.name, func(t *testing.T) {
			if got, err := EncodeTranscript(tc.events, tc.lim); got != nil || !errors.Is(err, tc.want) {
				t.Fatalf("encode=(%v,%v), want nil/%v", got, err, tc.want)
			}
			if tc.name == "zero-bytes" {
				if got, err := DecodeTranscript(standardFrame(make([]byte, 16)), tc.lim); got != nil || !errors.Is(err, ErrByteLimit) {
					t.Fatalf("decode=(%v,%v)", got, err)
				}
			}
		})
	}
	tooMany := make([]replay.Event, MaxEvents+1)
	for index := range tooMany {
		tooMany[index] = replay.Event{Phase: replay.PhaseIntent, Kind: replay.OperationCreate, NamespaceToken: 1, RunID: uint64(index + 1), OperationID: uint64(index + 1)}
	}
	if got, err := EncodeTranscript(tooMany, defaultLimits()); got != nil || !errors.Is(err, ErrEventLimit) {
		t.Fatalf("format event excess=(%v,%v)", got, err)
	}
	valid, err := EncodeTranscript(sampleTranscript(), defaultLimits())
	if err != nil {
		t.Fatal(err)
	}
	if got, err := DecodeTranscript(valid, Limits{MaxBytes: uint64(len(valid) - 1), MaxEvents: MaxEvents, MaxOperations: MaxEvents}); got != nil || !errors.Is(err, ErrByteLimit) {
		t.Fatalf("decode byte cap=(%v,%v)", got, err)
	}
	if got, err := DecodeTranscript(valid, Limits{MaxBytes: MaxEncodedBytes, MaxEvents: 3, MaxOperations: MaxEvents}); got != nil || !errors.Is(err, ErrEventLimit) {
		t.Fatalf("decode event cap=(%v,%v)", got, err)
	}
	if got, err := DecodeTranscript(valid, Limits{MaxBytes: MaxEncodedBytes, MaxEvents: 4, MaxOperations: 1}); got != nil || !errors.Is(err, ErrOperationLimit) {
		t.Fatalf("decode operation cap=(%v,%v)", got, err)
	}
	wide := Limits{MaxBytes: ^uint64(0), MaxEvents: ^uint64(0), MaxOperations: ^uint64(0)}
	if _, err := EncodeTranscript(nil, wide); err != nil {
		t.Fatalf("wide limits should admit empty transcript: %v", err)
	}
	wideEmpty, err := EncodeTranscript(nil, wide)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := DecodeTranscript(wideEmpty, wide); err != nil {
		t.Fatalf("wide limits should admit empty transcript: %v", err)
	}
}

func TestEncodeRejectsMalformedWireEvents(t *testing.T) {
	base := replay.Event{Phase: replay.PhaseIntent, Kind: replay.OperationCreate, NamespaceToken: 1, RunID: 1, OperationID: 1}
	invalid := []struct {
		name  string
		event replay.Event
		want  error
	}{
		{"phase", func() replay.Event { e := base; e.Phase = 9; return e }(), ErrEventPhase},
		{"kind", func() replay.Event { e := base; e.Kind = 9; return e }(), ErrEventKind},
		{"zero-id", func() replay.Event { e := base; e.OperationID = 0; return e }(), ErrEventIdentity},
		{"zero-run", func() replay.Event { e := base; e.RunID = 0; return e }(), ErrEventIdentity},
		{"zero-namespace", func() replay.Event { e := base; e.NamespaceToken = 0; return e }(), ErrEventIdentity},
		{"intent-outcome", func() replay.Event { e := base; e.Outcome = replay.OutcomeCreated; return e }(), ErrEventOutcome},
		{"finalizer-outcome", func() replay.Event {
			e := base
			e.Phase, e.Outcome = replay.PhaseFinalizeUnknown, replay.OutcomeNoEffect
			return e
		}(), ErrEventOutcome},
		{"create-ack", func() replay.Event {
			e := base
			e.Phase, e.Outcome = replay.PhaseResult, replay.OutcomeAcknowledged
			return e
		}(), ErrEventOutcome},
		{"cleanup-created", func() replay.Event {
			e := base
			e.Kind, e.Phase, e.Outcome = replay.OperationCleanup, replay.PhaseResult, replay.OutcomeCreated
			return e
		}(), ErrEventOutcome},
	}
	for _, tc := range invalid {
		t.Run(tc.name, func(t *testing.T) {
			if got, err := EncodeTranscript([]replay.Event{tc.event}, defaultLimits()); got != nil || !errors.Is(err, tc.want) {
				t.Fatalf("encode=(%v,%v), want nil/%v", got, err, tc.want)
			}
		})
	}
	malformedLater := sampleTranscript()
	malformedLater[len(malformedLater)-1].Outcome = replay.OutcomeCreated
	if got, err := EncodeTranscript(malformedLater, defaultLimits()); got != nil || !errors.Is(err, ErrEventOutcome) {
		t.Fatalf("malformed suffix exposed output=(%v,%v)", got, err)
	}
}

func TestRejectsEveryTruncationAndTrailingBytes(t *testing.T) {
	encoded, err := EncodeTranscript(sampleTranscript(), defaultLimits())
	if err != nil {
		t.Fatal(err)
	}
	for end := 0; end < len(encoded); end++ {
		if got, err := DecodeTranscript(encoded[:end], defaultLimits()); got != nil || err == nil {
			t.Fatalf("prefix %d accepted: %#v", end, got)
		}
	}
	withTrailing := append(append([]byte(nil), encoded...), 0)
	if got, err := DecodeTranscript(withTrailing, defaultLimits()); got != nil || err == nil {
		t.Fatalf("trailing byte accepted: %#v", got)
	}
}

func TestRejectsOuterAndInnerCorruption(t *testing.T) {
	base, err := EncodeTranscript(sampleTranscript()[:2], defaultLimits())
	if err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		name   string
		mutate func([]byte)
		want   error
	}{
		{"outer-magic", func(b []byte) { b[0] ^= 1 }, frame.ErrMagic},
		{"outer-version", func(b []byte) { b[4] = 2 }, frame.ErrVersion},
		{"outer-reserved", func(b []byte) { b[5] = 1 }, frame.ErrReserved},
		{"outer-checksum", func(b []byte) { b[len(b)-1] ^= 1 }, frame.ErrChecksum},
		{"inner-tag", func(b []byte) { b[12] = 'X'; fixChecksum(b) }, ErrTranscriptMagic},
		{"inner-version", func(b []byte) { b[16] = 2; fixChecksum(b) }, ErrSchemaVersion},
		{"inner-reserved", func(b []byte) { b[18] = 1; fixChecksum(b) }, ErrHeaderReserved},
		{"event-reserved", func(b []byte) { b[12+19] = 1; fixChecksum(b) }, ErrEventReserved},
		{"event-phase", func(b []byte) { b[12+16] = 9; fixChecksum(b) }, ErrEventPhase},
		{"event-kind", func(b []byte) { b[12+17] = 9; fixChecksum(b) }, ErrEventKind},
		{"event-outcome", func(b []byte) { b[12+32+18] = 9; fixChecksum(b) }, ErrEventOutcome},
		{"zero-namespace", func(b []byte) { clear(b[12+20 : 12+28]); fixChecksum(b) }, ErrEventIdentity},
		{"wrong-count", func(b []byte) { binary.LittleEndian.PutUint32(b[20:24], 3); fixChecksum(b) }, ErrTranscriptLength},
	} {
		t.Run(tc.name, func(t *testing.T) {
			bad := append([]byte(nil), base...)
			tc.mutate(bad)
			got, err := DecodeTranscript(bad, defaultLimits())
			if got != nil || !errors.Is(err, tc.want) {
				t.Fatalf("decode=(%#v,%v), want nil/%v", got, err, tc.want)
			}
		})
	}
	checkpointPayload := make([]byte, 24)
	copy(checkpointPayload, "DBCP")
	checkpointPayload[4], checkpointPayload[5] = 1, 1
	binary.LittleEndian.PutUint64(checkpointPayload[8:16], 1)
	wrongFamily, err := frame.Encode(checkpointPayload)
	if err != nil {
		t.Fatal(err)
	}
	if got, err := DecodeTranscript(wrongFamily, defaultLimits()); got != nil || !errors.Is(err, ErrTranscriptHeader) && !errors.Is(err, ErrTranscriptMagic) {
		t.Fatalf("wrong DBRF family accepted: %#v, %v", got, err)
	}
	wrongCount, err := EncodeTranscript(nil, defaultLimits())
	if err != nil {
		t.Fatal(err)
	}
	binary.LittleEndian.PutUint32(wrongCount[20:24], ^uint32(0))
	fixChecksum(wrongCount)
	if got, err := DecodeTranscript(wrongCount, defaultLimits()); got != nil || !errors.Is(err, ErrEventLimit) {
		t.Fatalf("uint32 max count=(%#v,%v)", got, err)
	}
}

func fixChecksum(b []byte) {
	binary.LittleEndian.PutUint32(b[len(b)-4:], crc32.Checksum(b[:len(b)-4], standardCastagnoli))
}

func FuzzDecodeTranscriptAgainstOracle(f *testing.F) {
	valid, _ := EncodeTranscript(sampleTranscript(), defaultLimits())
	f.Add(valid)
	f.Add(standardFrame(make([]byte, 16)))
	f.Add([]byte("DBRF"))
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 70_000 {
			t.Skip()
		}
		got, gotErr := DecodeTranscript(input, defaultLimits())
		want, wantErr := oracleDecode(input)
		if (gotErr == nil) != (wantErr == nil) || (gotErr == nil && !reflect.DeepEqual(got, want)) {
			t.Fatalf("codec/oracle disagreement: got=%#v err=%v want=%#v err=%v", got, gotErr, want, wantErr)
		}
		if gotErr != nil && got != nil {
			t.Fatal("refusal exposed partial events")
		}
	})
}

func oracleDecode(input []byte) ([]replay.Event, error) {
	if len(input) < 16 || len(input) > 65_536 || string(input[:4]) != "DBRF" || input[4] != 1 || input[5] != 0 || input[6] != 0 || input[7] != 0 {
		return nil, errors.New("outer")
	}
	length := binary.LittleEndian.Uint32(input[8:12])
	if uint64(length)+16 != uint64(len(input)) || binary.LittleEndian.Uint32(input[len(input)-4:]) != crc32.Checksum(input[:len(input)-4], standardCastagnoli) {
		return nil, errors.New("outer")
	}
	p := input[12 : len(input)-4]
	if len(p) < 16 || string(p[:4]) != "DBRI" || binary.LittleEndian.Uint16(p[4:6]) != 1 || p[6] != 0 || p[7] != 0 || p[12] != 0 || p[13] != 0 || p[14] != 0 || p[15] != 0 {
		return nil, errors.New("inner")
	}
	n := binary.LittleEndian.Uint32(p[8:12])
	if n > uint32(MaxEvents) || uint64(16)+uint64(n)*32 != uint64(len(p)) {
		return nil, errors.New("count")
	}
	events := make([]replay.Event, int(n))
	for i := range events {
		r := p[16+i*32 : 48+i*32]
		if r[3] != 0 || r[28] != 0 || r[29] != 0 || r[30] != 0 || r[31] != 0 {
			return nil, errors.New("reserved")
		}
		e := replay.Event{Phase: replay.Phase(r[0]), Kind: replay.OperationKind(r[1]), Outcome: replay.Outcome(r[2]), NamespaceToken: binary.LittleEndian.Uint64(r[4:12]), RunID: binary.LittleEndian.Uint64(r[12:20]), OperationID: binary.LittleEndian.Uint64(r[20:28])}
		if !oracleEventValid(e) {
			return nil, errors.New("event")
		}
		events[i] = e
	}
	return events, nil
}

func oracleEventValid(e replay.Event) bool {
	if e.NamespaceToken == 0 || e.RunID == 0 || e.OperationID == 0 || (e.Kind != replay.OperationCreate && e.Kind != replay.OperationCleanup) {
		return false
	}
	if e.Phase == replay.PhaseIntent || e.Phase == replay.PhaseFinalizeUnknown {
		return e.Outcome == replay.OutcomeUnknown
	}
	if e.Phase != replay.PhaseResult {
		return false
	}
	if e.Kind == replay.OperationCreate {
		return e.Outcome == replay.OutcomeUnknown || e.Outcome == replay.OutcomeCreated || e.Outcome == replay.OutcomeNoEffect
	}
	return e.Outcome == replay.OutcomeUnknown || e.Outcome == replay.OutcomeAcknowledged || e.Outcome == replay.OutcomeRefused || e.Outcome == replay.OutcomeUncertain
}
