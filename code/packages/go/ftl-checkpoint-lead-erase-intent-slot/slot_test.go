package ftlcheckpointleaderaseintentslot

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"hash/crc32"
	"math"
	"testing"

	ftlleadintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-lead-erase-intent-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func sampleRecord() ftlleadintent.Record {
	return ftlleadintent.Record{
		Bank: 1, Block: 127, Sequence: math.MaxUint64,
		SuccessorGeneration:  math.MaxUint64,
		PriorCompletedErases: 1<<53 - 1,
		Stale:                []bool{true, false, true, false, false, false, false, false, true},
	}
}

func blankPage() nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, SlotSize)}
}

func zeroOutcome(outcome nandpageprogramcuts.Outcome) bool {
	return outcome.State.Bytes == nil && !outcome.State.Programmed && !outcome.Acknowledged
}

func zeroRecord(record ftlleadintent.Record) bool {
	return record.Bank == 0 && record.Block == 0 && record.Sequence == 0 &&
		record.SuccessorGeneration == 0 && record.PriorCompletedErases == 0 && record.Stale == nil
}

func TestEncodeSlotMarkerIsLastByte(t *testing.T) {
	record := sampleRecord()
	frame, err := ftlleadintent.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	slot, err := EncodeSlot(record)
	if err != nil {
		t.Fatal(err)
	}
	if slot[SlotSize-1] != 0 {
		t.Fatalf("commit marker at terminal byte = %02x", slot[SlotSize-1])
	}
	if !bytes.Equal(slot[:ftlleadintent.FrameSize], frame[:]) {
		t.Fatalf("FTLR frame changed: got %x want %x", slot[:ftlleadintent.FrameSize], frame)
	}
	if SlotSize != 53 {
		t.Fatalf("slot width %d", SlotSize)
	}
}

func TestCodecRefusalPrecedesLowerProgramValidation(t *testing.T) {
	invalid := sampleRecord()
	invalid.Block = -1
	outcome, err := Program(nandpageprogramcuts.PageState{}, invalid, nandpageprogramcuts.Cut{Kind: 99})
	if err != ftlleadintent.ErrBlock {
		t.Fatalf("negative block error = %v, want exact ErrBlock", err)
	}
	if !zeroOutcome(outcome) {
		t.Fatalf("codec refusal returned outcome %#v", outcome)
	}
	slot, err := EncodeSlot(invalid)
	if err != ftlleadintent.ErrBlock || slot != ([SlotSize]byte{}) {
		t.Fatalf("EncodeSlot refusal = %x, %v", slot, err)
	}
}

func TestProgramPhysicalCutMatrix(t *testing.T) {
	record := sampleRecord()
	encoded, err := EncodeSlot(record)
	if err != nil {
		t.Fatal(err)
	}
	cuts := []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}}
	for prefix := 0; prefix < SlotSize; prefix++ {
		cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
	}
	cuts = append(cuts,
		nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia},
		nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete},
	)
	for _, cut := range cuts {
		before := blankPage()
		original := append([]byte(nil), before.Bytes...)
		outcome, err := Program(before, record, cut)
		if err != nil {
			t.Fatalf("cut %#v: %v", cut, err)
		}
		wantBytes, wantProgrammed, wantAck := modelProgram(original, encoded[:], cut)
		if !bytes.Equal(outcome.State.Bytes, wantBytes) || outcome.State.Programmed != wantProgrammed || outcome.Acknowledged != wantAck {
			t.Fatalf("cut %#v outcome bytes=%x programmed=%t ack=%t", cut, outcome.State.Bytes, outcome.State.Programmed, outcome.Acknowledged)
		}
		if !bytes.Equal(before.Bytes, original) || before.Programmed {
			t.Fatalf("cut %#v mutated caller page", cut)
		}
		got, state, err := Inspect(outcome.State)
		wantRecord, wantState, wantErr := modelInspect(wantBytes, wantProgrammed)
		if !sameError(err, wantErr) || state != wantState || !sameRecord(got, wantRecord) {
			t.Fatalf("cut %#v inspect = %#v,%v,%v; want %#v,%v,nil", cut, got, state, err, wantRecord, wantState)
		}
		if cut.Kind == nandpageprogramcuts.AfterPrefix && outcome.State.Bytes[SlotSize-1] != 0xff {
			t.Fatalf("AfterPrefix(%d) persisted terminal commit marker", cut.PrefixBytes)
		}
	}
}

func TestProgramRefusalIdentityAndConsumedRetry(t *testing.T) {
	record := sampleRecord()
	cases := []struct {
		name   string
		before nandpageprogramcuts.PageState
		cut    nandpageprogramcuts.Cut
		want   error
	}{
		{"invalid-state", nandpageprogramcuts.PageState{}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.BeforeAccept}, nandpageprogramcuts.ErrInvalidPageState},
		{"invalid-cut", blankPage(), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: SlotSize}, nandpageprogramcuts.ErrInvalidCut},
	}
	consumed, err := Program(blankPage(), record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil || !consumed.State.Programmed || consumed.Acknowledged {
		t.Fatalf("prefix-zero consumption = %#v,%v", consumed, err)
	}
	cases = append(cases, struct {
		name   string
		before nandpageprogramcuts.PageState
		cut    nandpageprogramcuts.Cut
		want   error
	}{"consumed-retry", consumed.State, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}, nandpageprogramcuts.ErrAlreadyProgrammed})
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			outcome, err := Program(test.before, record, test.cut)
			if err != test.want || !zeroOutcome(outcome) {
				t.Fatalf("got %#v,%v; want zero and exact %v", outcome, err, test.want)
			}
		})
	}
}

func TestInspectEnvelopeClassificationPrecedesDecode(t *testing.T) {
	for name, page := range map[string]nandpageprogramcuts.PageState{
		"erased": blankPage(),
		"spent": func() nandpageprogramcuts.PageState {
			p, _ := Program(blankPage(), sampleRecord(), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
			return p.State
		}(),
	} {
		t.Run(name, func(t *testing.T) {
			record, state, err := Inspect(page)
			want := ftlmappingrecordpage.Erased
			if name == "spent" {
				want = ftlmappingrecordpage.Spent
			}
			if err != nil || state != want || !zeroRecord(record) {
				t.Fatalf("got %#v,%v,%v; want zero record, %v, nil", record, state, err, want)
			}
		})
	}
}

func TestInspectCommittedRecordIsOwnedAndCodecErrorsAreExact(t *testing.T) {
	outcome, err := Program(blankPage(), sampleRecord(), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	original := append([]byte(nil), outcome.State.Bytes...)
	record, state, err := Inspect(outcome.State)
	if err != nil || state != ftlmappingrecordpage.Committed || !sameRecord(record, sampleRecord()) {
		t.Fatalf("valid inspect = %#v,%v,%v", record, state, err)
	}
	record.Stale[0] = false
	if !bytes.Equal(outcome.State.Bytes, original) {
		t.Fatal("mutating returned record changed the committed physical page")
	}
	outcome.State.Bytes[0] ^= 0xff
	if record.Bank != sampleRecord().Bank || record.Stale[0] {
		t.Fatal("mutating caller page bytes changed returned record")
	}

	for _, legacy := range []struct{ magic, frame string }{
		{"FTLE", "46544c450101090008070605040302010300000000000000070605040302010081010000000000000000000000000000f9c9db33"},
		{"FTLM", "46544c4d0101000001000000000000000000000000000000000000000000000000000000000000000000000000000000ea9f4434"},
	} {
		page := blankPage()
		frame, decodeErr := hex.DecodeString(legacy.frame)
		if decodeErr != nil || len(frame) != ftlleadintent.FrameSize {
			t.Fatalf("invalid pinned %s frame: %v", legacy.magic, decodeErr)
		}
		copy(page.Bytes[:ftlleadintent.FrameSize], frame)
		page.Bytes[SlotSize-1] = 0
		page.Programmed = true
		got, gotState, gotErr := Inspect(page)
		if gotErr != ftlleadintent.ErrMagic || gotState != 0 || !zeroRecord(got) {
			t.Fatalf("legacy %s = %#v,%v,%v", legacy.magic, got, gotState, gotErr)
		}
	}

	bad := blankPage()
	copy(bad.Bytes, "FTLR")
	bad.Bytes[SlotSize-1] = 0
	bad.Programmed = true
	got, gotState, gotErr := Inspect(bad)
	if gotErr != ftlleadintent.ErrVersion || gotState != 0 || !zeroRecord(got) {
		t.Fatalf("malformed FTLR = %#v,%v,%v", got, gotState, gotErr)
	}
}

func TestInspectMalformedEnvelopePreservesLowerErrors(t *testing.T) {
	cases := []struct {
		name string
		page nandpageprogramcuts.PageState
		want error
	}{
		{"wrong-width", nandpageprogramcuts.PageState{Bytes: []byte{0xff}}, nandpageprogramcuts.ErrInvalidPageState},
		{"unprogrammed-dirty", nandpageprogramcuts.PageState{Bytes: func() []byte { b := bytes.Repeat([]byte{0xff}, SlotSize); b[0] = 0; return b }()}, nandpageprogramcuts.ErrInvalidPageState},
		{"bad-marker", func() nandpageprogramcuts.PageState {
			p := blankPage()
			p.Programmed = true
			p.Bytes[SlotSize-1] = 1
			return p
		}(), ftlmappingrecordpage.ErrCommitMarker},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			record, state, err := Inspect(test.page)
			if err != test.want || state != 0 || !zeroRecord(record) {
				t.Fatalf("got %#v,%v,%v; want zero and exact %v", record, state, err, test.want)
			}
		})
	}
}

func FuzzInspectRaw(f *testing.F) {
	valid, err := Program(blankPage(), sampleRecord(), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		f.Fatal(err)
	}
	f.Add(valid.State.Bytes, true)
	f.Add(bytes.Repeat([]byte{0xff}, SlotSize), false)
	spent, _ := Program(blankPage(), sampleRecord(), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	f.Add(spent.State.Bytes, true)
	for _, magic := range []string{"FTLE", "FTLM"} {
		page := blankPage()
		copy(page.Bytes, magic)
		page.Bytes[SlotSize-1] = 0
		f.Add(page.Bytes, true)
	}
	badMarker := blankPage()
	badMarker.Programmed = true
	badMarker.Bytes[SlotSize-1] = 0x7f
	f.Add(badMarker.Bytes, true)
	badFrame := valid.State
	badFrame.Bytes[12] ^= 1
	f.Add(badFrame.Bytes, true)
	f.Add([]byte{0xff}, false)
	f.Fuzz(func(t *testing.T, raw []byte, programmed bool) {
		if len(raw) > SlotSize+2 {
			raw = raw[:SlotSize+2]
		}
		input := append([]byte(nil), raw...)
		page := nandpageprogramcuts.PageState{Bytes: raw, Programmed: programmed}
		gotRecord, gotState, gotErr := Inspect(page)
		wantRecord, wantState, wantErr := modelInspect(raw, programmed)
		if !sameError(gotErr, wantErr) || gotState != wantState || !sameRecord(gotRecord, wantRecord) {
			t.Fatalf("page %x programmed=%t: got %#v,%v,%v; model %#v,%v,%v", raw, programmed, gotRecord, gotState, gotErr, wantRecord, wantState, wantErr)
		}
		if !bytes.Equal(raw, input) {
			t.Fatal("Inspect mutated input")
		}
	})
}

// modelProgram is a test-local implementation of the lower cut contract.
func modelProgram(before, payload []byte, cut nandpageprogramcuts.Cut) ([]byte, bool, bool) {
	out := append([]byte(nil), before...)
	programmed, ack := false, false
	switch cut.Kind {
	case nandpageprogramcuts.BeforeAccept:
	case nandpageprogramcuts.AfterPrefix:
		copy(out[:cut.PrefixBytes], payload[:cut.PrefixBytes])
		programmed = true
	case nandpageprogramcuts.AfterMedia:
		copy(out, payload)
		programmed = true
	case nandpageprogramcuts.Complete:
		copy(out, payload)
		programmed, ack = true, true
	}
	return out, programmed, ack
}

func modelInspect(raw []byte, programmed bool) (ftlleadintent.Record, ftlmappingrecordpage.SlotState, error) {
	if len(raw) != SlotSize || (!programmed && !allFF(raw)) {
		return ftlleadintent.Record{}, 0, nandpageprogramcuts.ErrInvalidPageState
	}
	if !programmed {
		return ftlleadintent.Record{}, ftlmappingrecordpage.Erased, nil
	}
	if raw[SlotSize-1] == 0xff {
		return ftlleadintent.Record{}, ftlmappingrecordpage.Spent, nil
	}
	if raw[SlotSize-1] != 0 {
		return ftlleadintent.Record{}, 0, ftlmappingrecordpage.ErrCommitMarker
	}
	record, err := ftlleadintent.Decode(raw[:ftlleadintent.FrameSize])
	if err != nil {
		return ftlleadintent.Record{}, 0, err
	}
	return record, ftlmappingrecordpage.Committed, nil
}

func allFF(raw []byte) bool {
	for _, value := range raw {
		if value != 0xff {
			return false
		}
	}
	return true
}
func sameRecord(a, b ftlleadintent.Record) bool {
	if a.Bank != b.Bank || a.Block != b.Block || a.Sequence != b.Sequence || a.SuccessorGeneration != b.SuccessorGeneration || a.PriorCompletedErases != b.PriorCompletedErases || len(a.Stale) != len(b.Stale) {
		return false
	}
	for index := range a.Stale {
		if a.Stale[index] != b.Stale[index] {
			return false
		}
	}
	return true
}
func sameError(a, b error) bool {
	return a == b || (a != nil && b != nil && errors.Is(a, b) && errors.Is(b, a))
}
func mustEncode(t *testing.T, record ftlleadintent.Record) [ftlleadintent.FrameSize]byte {
	t.Helper()
	frame, err := ftlleadintent.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func TestReservedMaskUnusedBitAndChecksumOrder(t *testing.T) {
	record := sampleRecord()
	record.Stale = []bool{true, false, false}
	frame := mustEncode(t, record)
	frame[32] |= 0x80 // width is three, so this bit is outside the declared mask.
	binary.LittleEndian.PutUint32(frame[48:52], crc32.Checksum(frame[:48], crc32.MakeTable(crc32.Castagnoli)))
	page := blankPage()
	copy(page.Bytes, frame[:])
	page.Bytes[SlotSize-1] = 0
	page.Programmed = true
	record, state, err := Inspect(page)
	if err != ftlleadintent.ErrUnusedBits || state != 0 || !zeroRecord(record) {
		t.Fatalf("partial-width unused bit: %#v,%v,%v", record, state, err)
	}
}
