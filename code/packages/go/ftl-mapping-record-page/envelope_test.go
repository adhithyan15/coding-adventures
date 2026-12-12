package ftlmappingrecordpage

import (
	"bytes"
	"encoding/hex"
	"errors"
	"testing"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const pinnedEraseIntentFrame = "46544c450101090008070605040302010300000000000000070605040302010081010000000000000000000000000000f9c9db33"

func TestInspectEnvelopePhysicalClassificationGrid(t *testing.T) {
	for _, programmed := range []bool{false, true} {
		for _, fill := range []byte{0xff, 0x00} {
			for terminalValue := 0; terminalValue <= 0xff; terminalValue++ {
				terminal := byte(terminalValue)
				page := nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{fill}, pageSize), Programmed: programmed}
				page.Bytes[pageSize-1] = terminal
				wantState, wantErr := legacyPhysicalState(page)
				frame, state, err := InspectEnvelope(page)
				if state != wantState || err != wantErr {
					t.Fatalf("programmed=%t fill=%02x terminal=%02x state=%v err=%v; want state=%v err=%v", programmed, fill, terminal, state, err, wantState, wantErr)
				}
				if state != Committed && frame != ([ftlmappingrecord.FrameSize]byte{}) {
					t.Fatalf("noncommitted state exposed frame bytes: programmed=%t fill=%02x terminal=%02x frame=%x", programmed, fill, terminal, frame)
				}
				if state == Committed && !bytes.Equal(frame[:], page.Bytes[:ftlmappingrecord.FrameSize]) {
					t.Fatalf("committed frame differs from physical bytes: programmed=%t fill=%02x terminal=%02x", programmed, fill, terminal)
				}
				gotRecord, gotSlot, gotInspectErr := Inspect(page)
				wantRecord, wantSlot, wantInspectErr := legacyInspect(page)
				if gotRecord != wantRecord || gotSlot != wantSlot || gotInspectErr != wantInspectErr {
					t.Fatalf("legacy outcome mismatch programmed=%t fill=%02x terminal=%02x: (%+v,%v,%v) vs (%+v,%v,%v)", programmed, fill, terminal, gotRecord, gotSlot, gotInspectErr, wantRecord, wantSlot, wantInspectErr)
				}
			}
		}
	}
	for _, width := range []int{0, pageSize - 1, pageSize + 1} {
		for _, programmed := range []bool{false, true} {
			page := nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0}, width), Programmed: programmed}
			frame, state, err := InspectEnvelope(page)
			if !errors.Is(err, nandpageprogramcuts.ErrInvalidPageState) || state != 0 || frame != ([ftlmappingrecord.FrameSize]byte{}) {
				t.Fatalf("width=%d programmed=%t got frame=%x state=%v err=%v", width, programmed, frame, state, err)
			}
		}
	}
}

func TestInspectEnvelopeCommittedFrameIsDetached(t *testing.T) {
	record := slotExamples()[0]
	payload, err := EncodeSlot(record)
	if err != nil {
		t.Fatal(err)
	}
	page := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), payload[:]...), Programmed: true}
	frame, state, err := InspectEnvelope(page)
	if err != nil || state != Committed || !bytes.Equal(frame[:], payload[:ftlmappingrecord.FrameSize]) {
		t.Fatalf("envelope frame=%x state=%v err=%v", frame, state, err)
	}
	want := frame
	page.Bytes[0] ^= 0xff
	if frame != want {
		t.Fatal("frame aliases page bytes")
	}
	frame[0] ^= 0xff
	if page.Bytes[0] != payload[0]^0xff {
		t.Fatal("returned frame write changed page bytes")
	}
}

func TestInspectPreservesLegacyMappingBehavior(t *testing.T) {
	valid, err := EncodeSlot(slotExamples()[0])
	if err != nil {
		t.Fatal(err)
	}
	states := []nandpageprogramcuts.PageState{
		erasedSlotPage(),
		{Bytes: bytes.Repeat([]byte{0xff}, pageSize), Programmed: true},
		{Bytes: append([]byte(nil), valid[:]...), Programmed: true},
		{Bytes: append([]byte(nil), valid[:]...), Programmed: false},
		{Bytes: bytes.Repeat([]byte{0}, pageSize), Programmed: true},
		{Bytes: bytes.Repeat([]byte{0}, pageSize), Programmed: false},
		{Bytes: append([]byte(nil), valid[:]...), Programmed: true},
	}
	states[2].Bytes[0] ^= 1 // A committed envelope whose record checksum is damaged.
	states[6].Bytes[pageSize-1] = 0x7f
	for index, page := range states {
		gotRecord, gotState, gotErr := Inspect(page)
		wantRecord, wantState, wantErr := legacyInspect(page)
		if gotRecord != wantRecord || gotState != wantState || gotErr != wantErr {
			t.Fatalf("case %d Inspect=(%+v,%v,%v), legacy=(%+v,%v,%v)", index, gotRecord, gotState, gotErr, wantRecord, wantState, wantErr)
		}
	}
}

func TestInspectEnvelopeProgramCutsAndFullFramePrefix(t *testing.T) {
	record := slotExamples()[0]
	mappingPayload, err := EncodeSlot(record)
	if err != nil {
		t.Fatal(err)
	}
	intentFrame, err := hex.DecodeString(pinnedEraseIntentFrame)
	if err != nil || len(intentFrame) != ftlmappingrecord.FrameSize {
		t.Fatalf("bad pinned erase-intent frame: %v", err)
	}
	var intentPayload [pageSize]byte
	copy(intentPayload[:], intentFrame)
	intentPayload[pageSize-1] = 0

	for _, test := range []struct {
		name    string
		payload [pageSize]byte
		mapping bool
	}{
		{"mapping", mappingPayload, true},
		{"erase-intent", intentPayload, false},
	} {
		t.Run(test.name, func(t *testing.T) {
			cuts := []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}}
			for prefix := 0; prefix < pageSize; prefix++ {
				cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
			}
			cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			for _, cut := range cuts {
				outcome, err := nandpageprogramcuts.Apply(pageSize, erasedSlotPage(), test.payload[:], cut)
				if err != nil {
					t.Fatalf("Apply(%+v): %v", cut, err)
				}
				frame, state, err := InspectEnvelope(outcome.State)
				if err != nil {
					t.Fatalf("InspectEnvelope(%+v): %v", cut, err)
				}
				wantState := Spent
				if cut.Kind == nandpageprogramcuts.BeforeAccept {
					wantState = Erased
				} else if cut.Kind == nandpageprogramcuts.AfterMedia || cut.Kind == nandpageprogramcuts.Complete {
					wantState = Committed
				}
				if state != wantState {
					t.Fatalf("cut=%+v state=%v want=%v", cut, state, wantState)
				}
				if state == Committed {
					if !bytes.Equal(frame[:], test.payload[:ftlmappingrecord.FrameSize]) {
						t.Fatalf("committed frame differs at cut %+v", cut)
					}
				} else if frame != ([ftlmappingrecord.FrameSize]byte{}) {
					t.Fatalf("uncommitted cut %+v exposed frame %x", cut, frame)
				}
				if test.mapping {
					got, oldState, inspectErr := Inspect(outcome.State)
					wantRecord := ftlmappingrecord.Record{}
					if wantState == Committed {
						wantRecord = record
					} else if wantState == Erased {
						// The legacy inspector returns a zero record for an erased page.
					}
					if inspectErr != nil || oldState != wantState || got != wantRecord {
						t.Fatalf("legacy mapping Inspect at %+v=(%+v,%v,%v)", cut, got, oldState, inspectErr)
					}
				}
			}
		})
	}
}

func TestFullFramePrefixIsNotCommitted(t *testing.T) {
	mappingPayload, err := EncodeSlot(slotExamples()[0])
	if err != nil {
		t.Fatal(err)
	}
	intentFrame, err := hex.DecodeString(pinnedEraseIntentFrame)
	if err != nil || len(intentFrame) != ftlmappingrecord.FrameSize {
		t.Fatalf("bad pinned erase-intent frame: %v", err)
	}
	var intentPayload [pageSize]byte
	copy(intentPayload[:], intentFrame)
	intentPayload[pageSize-1] = 0
	for _, test := range []struct {
		name    string
		payload []byte
	}{
		{"mapping", mappingPayload[:]},
		{"erase-intent", intentPayload[:]},
	} {
		outcome, err := nandpageprogramcuts.Apply(pageSize, erasedSlotPage(), test.payload, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: ftlmappingrecord.FrameSize})
		if err != nil {
			t.Fatal(err)
		}
		if !outcome.State.Programmed || !bytes.Equal(outcome.State.Bytes[:ftlmappingrecord.FrameSize], test.payload[:ftlmappingrecord.FrameSize]) || outcome.State.Bytes[pageSize-1] != 0xff {
			t.Fatalf("setup failed for %s full-frame prefix", test.name)
		}
		frame, state, err := InspectEnvelope(outcome.State)
		if err != nil || state != Spent || frame != ([ftlmappingrecord.FrameSize]byte{}) {
			t.Fatalf("full 52-byte %s prefix exposed uncommitted frame: state=%v err=%v frame=%x", test.name, state, err, frame)
		}
	}
}

func FuzzInspectEnvelope(f *testing.F) {
	f.Add(bytes.Repeat([]byte{0xff}, pageSize), false)
	payload, _ := EncodeSlot(slotExamples()[0])
	f.Add(append([]byte(nil), payload[:]...), true)
	spent := append([]byte(nil), payload[:]...)
	spent[pageSize-1] = 0xff
	f.Add(spent, true)
	f.Add(bytes.Repeat([]byte{0}, pageSize), false)
	f.Fuzz(func(t *testing.T, input []byte, programmed bool) {
		frame, state, err := InspectEnvelope(nandpageprogramcuts.PageState{Bytes: input, Programmed: programmed})
		if err != nil {
			if frame != ([ftlmappingrecord.FrameSize]byte{}) || state != 0 {
				t.Fatalf("refusal exposed state/frame: state=%v frame=%x err=%v", state, frame, err)
			}
			return
		}
		switch state {
		case Erased, Spent:
			if frame != ([ftlmappingrecord.FrameSize]byte{}) {
				t.Fatalf("noncommitted state %v exposed frame %x", state, frame)
			}
		case Committed:
			if !bytes.Equal(frame[:], input[:ftlmappingrecord.FrameSize]) {
				t.Fatalf("committed frame mismatch: %x vs input %x", frame, input[:ftlmappingrecord.FrameSize])
			}
		default:
			t.Fatalf("successful inspection returned unknown state %d", state)
		}
	})
}

func legacyPhysicalState(page nandpageprogramcuts.PageState) (SlotState, error) {
	if len(page.Bytes) != pageSize || (!page.Programmed && !modelAllErased(page.Bytes)) {
		return 0, nandpageprogramcuts.ErrInvalidPageState
	}
	if !page.Programmed {
		return Erased, nil
	}
	terminal := page.Bytes[ftlmappingrecord.FrameSize]
	if terminal == 0xff {
		return Spent, nil
	}
	if terminal != 0 {
		return 0, ErrCommitMarker
	}
	return Committed, nil
}

func legacyInspect(page nandpageprogramcuts.PageState) (ftlmappingrecord.Record, SlotState, error) {
	if len(page.Bytes) != pageSize || (!page.Programmed && !modelAllErased(page.Bytes)) {
		return ftlmappingrecord.Record{}, 0, nandpageprogramcuts.ErrInvalidPageState
	}
	if !page.Programmed {
		return ftlmappingrecord.Record{}, Erased, nil
	}
	terminal := page.Bytes[ftlmappingrecord.FrameSize]
	if terminal == 0xff {
		return ftlmappingrecord.Record{}, Spent, nil
	}
	if terminal != 0 {
		return ftlmappingrecord.Record{}, 0, ErrCommitMarker
	}
	record, err := ftlmappingrecord.Decode(page.Bytes[:ftlmappingrecord.FrameSize])
	if err != nil {
		return ftlmappingrecord.Record{}, 0, err
	}
	return record, Committed, nil
}

func modelAllErased(page []byte) bool {
	for _, value := range page {
		if value != 0xff {
			return false
		}
	}
	return true
}
