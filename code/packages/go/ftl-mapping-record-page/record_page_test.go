package ftlmappingrecordpage_test

import (
	"bytes"
	"encoding/hex"
	"errors"
	"math/rand"
	"strconv"
	"testing"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestExhaustAll56ProgramCutsForBothRecordKinds(t *testing.T) {
	for _, record := range exampleRecords() {
		frame, err := ftlmappingrecord.Encode(record)
		if err != nil {
			t.Fatal(err)
		}
		payload := make([]byte, ftlmappingrecord.FrameSize+1)
		copy(payload, frame[:])
		payload[ftlmappingrecord.FrameSize] = 0
		cuts := []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}}
		for prefix := 0; prefix < len(payload); prefix++ {
			cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
		}
		cuts = append(cuts,
			nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia},
			nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete},
		)
		if len(cuts) != 56 {
			t.Fatalf("cut enumeration=%d; want 56", len(cuts))
		}
		for _, cut := range cuts {
			t.Run(recordName(record)+"/"+cutName(cut), func(t *testing.T) {
				before := erasedPage()
				beforeCopy := clonePage(before)
				want, wantAcknowledged := modelProgram(before, payload, cut)
				got, gotErr := ftlmappingrecordpage.Program(before, record, cut)
				if gotErr != nil {
					t.Fatalf("Program(%+v) refused: %v", cut, gotErr)
				}
				if got.Acknowledged != wantAcknowledged || got.State.Programmed != want.Programmed || !bytes.Equal(got.State.Bytes, want.Bytes) {
					t.Fatalf("Program(%+v)=%+v ack=%t; model=%+v ack=%t", cut, got.State, got.Acknowledged, want, wantAcknowledged)
				}
				if !bytes.Equal(before.Bytes, beforeCopy.Bytes) || before.Programmed != beforeCopy.Programmed {
					t.Fatal("Program changed its input page")
				}
				before.Bytes[0] ^= 0xff
				if !bytes.Equal(got.State.Bytes, want.Bytes) {
					t.Fatal("successor aliases input page storage")
				}
				wantRecord, wantState, wantErr := modelInspect(want)
				gotRecord, gotState, gotErr := ftlmappingrecordpage.Inspect(got.State)
				if !sameError(gotErr, wantErr) || gotState != wantState || gotRecord != wantRecord {
					t.Fatalf("Inspect=%+v/%v/%v; model=%+v/%v/%v", gotRecord, gotState, gotErr, wantRecord, wantState, wantErr)
				}
				if gotState == ftlmappingrecordpage.Committed {
					again, againState, againErr := ftlmappingrecordpage.Inspect(got.State)
					if againErr != nil || againState != ftlmappingrecordpage.Committed || again != record {
						t.Fatalf("repeated Inspect=%+v/%v/%v", again, againState, againErr)
					}
				}
				if got.State.Programmed {
					refused, refusedErr := ftlmappingrecordpage.Program(got.State, record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
					if !errors.Is(refusedErr, nandpageprogramcuts.ErrAlreadyProgrammed) || !zeroOutcome(refused) {
						t.Fatalf("reprogram=%+v/%v; want zero/already-programmed", refused, refusedErr)
					}
				}
			})
		}
	}
}

func TestSequence406CRCFFPrefixRemainsSpent(t *testing.T) {
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 406}
	frame, err := ftlmappingrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	if got := hex.EncodeToString(frame[:]); got != "46544c4d0101000096010000000000000000000000000000000000000000000000000000000000000000000000000000155062ff" {
		t.Fatalf("sequence-406 codec frame=%s", got)
	}
	for _, prefix := range []int{51, 52} {
		out, err := ftlmappingrecordpage.Program(erasedPage(), record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
		if err != nil || !out.State.Programmed || out.Acknowledged {
			t.Fatalf("prefix %d Program=%+v/%v", prefix, out, err)
		}
		if !bytes.Equal(out.State.Bytes[:ftlmappingrecord.FrameSize], frame[:]) || out.State.Bytes[ftlmappingrecord.FrameSize] != 0xff {
			t.Fatalf("prefix %d failed byte-identical CRC-frame witness: %x", prefix, out.State.Bytes)
		}
		got, state, err := ftlmappingrecordpage.Inspect(out.State)
		if err != nil || state != ftlmappingrecordpage.Spent || got != (ftlmappingrecord.Record{}) {
			t.Fatalf("prefix %d must remain spent: %+v/%v/%v", prefix, got, state, err)
		}
	}
}

func TestStrictPrefixesNeverCommitTerminalMarker(t *testing.T) {
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1}
	for prefix := 0; prefix < 53; prefix++ {
		out, err := ftlmappingrecordpage.Program(erasedPage(), record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
		if err != nil {
			t.Fatalf("prefix %d Program: %v", prefix, err)
		}
		if out.State.Bytes[52] != 0xff {
			t.Fatalf("strict prefix wrote terminal commit byte at prefix %d: %02x", prefix, out.State.Bytes[52])
		}
		if got, state, err := ftlmappingrecordpage.Inspect(out.State); err != nil || state != ftlmappingrecordpage.Spent || got != (ftlmappingrecord.Record{}) {
			t.Fatalf("strict prefix %d became visible: %+v/%v/%v", prefix, got, state, err)
		}
	}
}

func TestAfterMediaCommitsWithoutAcknowledgement(t *testing.T) {
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 406}
	out, err := ftlmappingrecordpage.Program(erasedPage(), record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil || out.Acknowledged {
		t.Fatalf("AfterMedia acknowledgement=%t error=%v", out.Acknowledged, err)
	}
	got, state, err := ftlmappingrecordpage.Inspect(out.State)
	if err != nil || state != ftlmappingrecordpage.Committed || got != record {
		t.Fatalf("AfterMedia committed inspection=%+v/%v/%v", got, state, err)
	}
}

func TestInspectMalformedPagesAndCommittedCodecErrors(t *testing.T) {
	if got, state, err := ftlmappingrecordpage.Inspect(nandpageprogramcuts.PageState{}); !errors.Is(err, nandpageprogramcuts.ErrInvalidPageState) || got != (ftlmappingrecord.Record{}) || state != 0 {
		t.Fatalf("wrong-length inspect=%+v/%v/%v", got, state, err)
	}
	badClear := erasedPage()
	badClear.Bytes[0] = 0
	if got, state, err := ftlmappingrecordpage.Inspect(badClear); !errors.Is(err, nandpageprogramcuts.ErrInvalidPageState) || got != (ftlmappingrecord.Record{}) || state != 0 {
		t.Fatalf("uncleared erased page=%+v/%v/%v", got, state, err)
	}
	for _, terminal := range []byte{1, 0x7f} {
		bad := erasedPage()
		bad.Programmed = true
		bad.Bytes[ftlmappingrecord.FrameSize] = terminal
		if got, state, err := ftlmappingrecordpage.Inspect(bad); !errors.Is(err, ftlmappingrecordpage.ErrCommitMarker) || got != (ftlmappingrecord.Record{}) || state != 0 {
			t.Fatalf("terminal %02x inspect=%+v/%v/%v", terminal, got, state, err)
		}
	}
	for _, test := range []struct {
		name string
		edit func([]byte)
		want error
	}{
		{"bad magic", func(b []byte) { b[0] ^= 1 }, ftlmappingrecord.ErrMagic},
		{"bad checksum", func(b []byte) { b[48] ^= 1 }, ftlmappingrecord.ErrChecksum},
	} {
		t.Run(test.name, func(t *testing.T) {
			record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1}
			frame, err := ftlmappingrecord.Encode(record)
			if err != nil {
				t.Fatal(err)
			}
			page := nandpageprogramcuts.PageState{Bytes: make([]byte, ftlmappingrecord.FrameSize+1), Programmed: true}
			for index := range page.Bytes {
				page.Bytes[index] = 0xff
			}
			copy(page.Bytes, frame[:])
			page.Bytes[ftlmappingrecord.FrameSize] = 0
			test.edit(page.Bytes[:ftlmappingrecord.FrameSize])
			got, state, err := ftlmappingrecordpage.Inspect(page)
			if !errors.Is(err, test.want) || got != (ftlmappingrecord.Record{}) || state != 0 {
				t.Fatalf("committed corrupt frame=%+v/%v/%v; want zero/%v", got, state, err, test.want)
			}
		})
	}
}

func TestProgramForwardsValidationErrorsInCodecThenPageOrder(t *testing.T) {
	badRecord := ftlmappingrecord.Record{}
	badPage := nandpageprogramcuts.PageState{Bytes: []byte{1}}
	badCut := nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.CutKind(255)}
	if got, err := ftlmappingrecordpage.Program(badPage, badRecord, badCut); !errors.Is(err, ftlmappingrecord.ErrKind) || !zeroOutcome(got) {
		t.Fatalf("codec validation order: %+v/%v", got, err)
	}
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1}
	if got, err := ftlmappingrecordpage.Program(badPage, record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}); !errors.Is(err, nandpageprogramcuts.ErrInvalidPageState) || !zeroOutcome(got) {
		t.Fatalf("invalid page error forwarding: %+v/%v", got, err)
	}
	page := erasedPage()
	if got, err := ftlmappingrecordpage.Program(page, record, badCut); !errors.Is(err, nandpageprogramcuts.ErrInvalidCut) || !zeroOutcome(got) {
		t.Fatalf("invalid cut error forwarding: %+v/%v", got, err)
	}
	programmed := erasedPage()
	programmed.Programmed = true
	if got, err := ftlmappingrecordpage.Program(programmed, record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 53}); !errors.Is(err, nandpageprogramcuts.ErrInvalidCut) || !zeroOutcome(got) {
		t.Fatalf("cut validation must precede already-programmed: %+v/%v", got, err)
	}
}

func TestBeforeAcceptCanBeRetriedWithoutSpending(t *testing.T) {
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1}
	first, err := ftlmappingrecordpage.Program(erasedPage(), record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.BeforeAccept})
	if err != nil || first.State.Programmed || first.Acknowledged {
		t.Fatalf("before-accept result=%+v/%v", first, err)
	}
	if got, state, err := ftlmappingrecordpage.Inspect(first.State); err != nil || state != ftlmappingrecordpage.Erased || got != (ftlmappingrecord.Record{}) {
		t.Fatalf("before-accept slot=%+v/%v/%v", got, state, err)
	}
	second, err := ftlmappingrecordpage.Program(first.State, record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || !second.State.Programmed || !second.Acknowledged {
		t.Fatalf("retry after non-acceptance=%+v/%v", second, err)
	}
}

func TestSeededPageCommandHistories(t *testing.T) {
	const seed int64 = 0xDB05E2A
	random := rand.New(rand.NewSource(seed))
	accepted, refused := 0, 0
	for history := 0; history < 256; history++ {
		pages := make([]nandpageprogramcuts.PageState, 4)
		for index := range pages {
			pages[index] = erasedPage()
		}
		for step := 0; step < 32; step++ {
			command := byte(random.Intn(256))
			pageIndex := int(command & 3)
			record := exampleRecords()[(command>>2)&1]
			cut := nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.CutKind((command >> 3) & 7), PrefixBytes: int(command)%56 - 1}
			frame, err := ftlmappingrecord.Encode(record)
			if err != nil {
				t.Fatal(err)
			}
			payload := append(append([]byte(nil), frame[:]...), 0)
			wantPage, wantAck, wantErr := modelProgramChecked(pages[pageIndex], payload, cut)
			got, gotErr := ftlmappingrecordpage.Program(pages[pageIndex], record, cut)
			if !sameError(gotErr, wantErr) {
				t.Fatalf("seed 0x%x history %d step %d error=%v; model=%v", seed, history, step, gotErr, wantErr)
			}
			if wantErr != nil {
				refused++
				if !zeroOutcome(got) {
					t.Fatalf("seeded refusal returned nonzero outcome: %+v", got)
				}
			} else {
				accepted++
				if got.Acknowledged != wantAck || got.State.Programmed != wantPage.Programmed || !bytes.Equal(got.State.Bytes, wantPage.Bytes) {
					t.Fatalf("seed 0x%x history %d step %d state=%+v ack=%t; model=%+v ack=%t", seed, history, step, got.State, got.Acknowledged, wantPage, wantAck)
				}
				pages[pageIndex] = clonePage(wantPage)
			}
			wantRecord, wantState, inspectErr := modelInspect(pages[pageIndex])
			gotRecord, gotState, actualInspectErr := ftlmappingrecordpage.Inspect(pages[pageIndex])
			if !sameError(actualInspectErr, inspectErr) || gotRecord != wantRecord || gotState != wantState {
				t.Fatalf("seeded post-step inspect=%+v/%v/%v; model=%+v/%v/%v", gotRecord, gotState, actualInspectErr, wantRecord, wantState, inspectErr)
			}
		}
	}
	if accepted == 0 || refused == 0 {
		t.Fatalf("seeded histories accepted=%d refused=%d", accepted, refused)
	}
	t.Logf("seed 0x%x checked %d page commands: %d accepted, %d refused", seed, accepted+refused, accepted, refused)
}

func FuzzInspectArbitraryPage(f *testing.F) {
	frame, _ := hex.DecodeString("46544c4d0101000001000000000000000000000000000000000000000000000000000000000000000000000000000000ea9f4434")
	committed := append(append([]byte(nil), frame...), 0)
	spent := append(append([]byte(nil), frame...), 0xff)
	f.Add([]byte{}, false)
	f.Add(bytes.Repeat([]byte{0xff}, 53), false)
	f.Add(committed, true)
	f.Add(spent, true)
	f.Fuzz(func(t *testing.T, raw []byte, programmed bool) {
		if len(raw) > 256 {
			t.Skip()
		}
		page := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), raw...), Programmed: programmed}
		wantRecord, wantState, wantErr := modelInspect(page)
		gotRecord, gotState, gotErr := ftlmappingrecordpage.Inspect(page)
		if !sameError(gotErr, wantErr) || gotRecord != wantRecord || gotState != wantState {
			t.Fatalf("Inspect(len=%d programmed=%t)=%+v/%v/%v; model=%+v/%v/%v", len(raw), programmed, gotRecord, gotState, gotErr, wantRecord, wantState, wantErr)
		}
	})
}

func FuzzPageCommandHistory(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 4, 5, 6, 7, 8})
	f.Add([]byte{0xff, 0x02, 0x1a, 0x43, 0x61, 0x87})
	f.Add([]byte{9, 10, 11})
	f.Add([]byte{8, 9, 10, 11})
	f.Add([]byte{10})
	f.Add([]byte{11})
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 64 {
			t.Skip()
		}
		page := erasedPage()
		for index, command := range commands {
			record := exampleRecords()[int((command>>1)&1)]
			cut := nandpageprogramcuts.Cut{
				Kind:        nandpageprogramcuts.CutKind(command & 7),
				PrefixBytes: int((command>>3)%56) - 1,
			}
			frame, err := ftlmappingrecord.Encode(record)
			if err != nil {
				t.Fatal(err)
			}
			payload := append(append([]byte(nil), frame[:]...), byte(0))
			wantPage, wantAck, wantErr := modelProgramChecked(page, payload, cut)
			got, gotErr := ftlmappingrecordpage.Program(page, record, cut)
			if !sameError(gotErr, wantErr) {
				t.Fatalf("step %d cut=%+v error=%v; model=%v", index, cut, gotErr, wantErr)
			}
			if wantErr != nil {
				if !zeroOutcome(got) {
					t.Fatalf("step %d refusal returned nonzero outcome: %+v", index, got)
				}
			} else {
				if got.Acknowledged != wantAck || got.State.Programmed != wantPage.Programmed || !bytes.Equal(got.State.Bytes, wantPage.Bytes) {
					t.Fatalf("step %d state=%+v ack=%t; model=%+v ack=%t", index, got.State, got.Acknowledged, wantPage, wantAck)
				}
				page = clonePage(wantPage)
			}
			wantRecord, wantState, inspectErr := modelInspect(page)
			gotRecord, gotState, actualInspectErr := ftlmappingrecordpage.Inspect(page)
			if !sameError(actualInspectErr, inspectErr) || gotRecord != wantRecord || gotState != wantState {
				t.Fatalf("step %d post-command Inspect=%+v/%v/%v; model=%+v/%v/%v", index, gotRecord, gotState, actualInspectErr, wantRecord, wantState, inspectErr)
			}
		}
	})
}

func exampleRecords() []ftlmappingrecord.Record {
	return []ftlmappingrecord.Record{
		{Kind: ftlmappingrecord.Publish, Sequence: 1},
		{Kind: ftlmappingrecord.Lose, Sequence: 0x0f0e0d0c0b0a0908, Logical: 0x0102030405060708, Physical: 0x5152535455565758, CompletedErases: 0x001f1e1d1c1b1a19, PriorPublication: 0x0001020304050607},
	}
}

func modelProgram(before nandpageprogramcuts.PageState, payload []byte, cut nandpageprogramcuts.Cut) (nandpageprogramcuts.PageState, bool) {
	state := clonePage(before)
	acknowledged := false
	switch cut.Kind {
	case nandpageprogramcuts.BeforeAccept:
	case nandpageprogramcuts.AfterPrefix:
		copy(state.Bytes[:cut.PrefixBytes], payload[:cut.PrefixBytes])
		state.Programmed = true
	case nandpageprogramcuts.AfterMedia:
		copy(state.Bytes, payload)
		state.Programmed = true
	case nandpageprogramcuts.Complete:
		copy(state.Bytes, payload)
		state.Programmed = true
		acknowledged = true
	}
	return state, acknowledged
}

func modelProgramChecked(before nandpageprogramcuts.PageState, payload []byte, cut nandpageprogramcuts.Cut) (nandpageprogramcuts.PageState, bool, error) {
	if len(before.Bytes) != 53 || (!before.Programmed && !allErased(before.Bytes)) {
		return nandpageprogramcuts.PageState{}, false, nandpageprogramcuts.ErrInvalidPageState
	}
	if len(payload) != 53 {
		return nandpageprogramcuts.PageState{}, false, nandpageprogramcuts.ErrWrongPayloadLength
	}
	validCut := true
	switch cut.Kind {
	case nandpageprogramcuts.BeforeAccept, nandpageprogramcuts.AfterMedia, nandpageprogramcuts.Complete:
		validCut = cut.PrefixBytes == 0
	case nandpageprogramcuts.AfterPrefix:
		validCut = cut.PrefixBytes >= 0 && cut.PrefixBytes < 53
	default:
		validCut = false
	}
	if !validCut {
		return nandpageprogramcuts.PageState{}, false, nandpageprogramcuts.ErrInvalidCut
	}
	if before.Programmed {
		return nandpageprogramcuts.PageState{}, false, nandpageprogramcuts.ErrAlreadyProgrammed
	}
	state, acknowledged := modelProgram(before, payload, cut)
	return state, acknowledged, nil
}

func modelInspect(page nandpageprogramcuts.PageState) (ftlmappingrecord.Record, ftlmappingrecordpage.SlotState, error) {
	if len(page.Bytes) != 53 || (!page.Programmed && !allErased(page.Bytes)) {
		return ftlmappingrecord.Record{}, 0, nandpageprogramcuts.ErrInvalidPageState
	}
	if !page.Programmed {
		return ftlmappingrecord.Record{}, ftlmappingrecordpage.Erased, nil
	}
	switch page.Bytes[52] {
	case 0xff:
		return ftlmappingrecord.Record{}, ftlmappingrecordpage.Spent, nil
	case 0:
		record, err := ftlmappingrecord.Decode(page.Bytes[:52])
		if err != nil {
			return ftlmappingrecord.Record{}, 0, err
		}
		return record, ftlmappingrecordpage.Committed, nil
	default:
		return ftlmappingrecord.Record{}, 0, ftlmappingrecordpage.ErrCommitMarker
	}
}

func erasedPage() nandpageprogramcuts.PageState {
	page := nandpageprogramcuts.PageState{Bytes: make([]byte, 53)}
	for index := range page.Bytes {
		page.Bytes[index] = 0xff
	}
	return page
}

func clonePage(page nandpageprogramcuts.PageState) nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
}

func allErased(page []byte) bool {
	for _, value := range page {
		if value != 0xff {
			return false
		}
	}
	return true
}

func sameError(got, want error) bool {
	if want == nil {
		return got == nil
	}
	return errors.Is(got, want)
}

func zeroOutcome(outcome nandpageprogramcuts.Outcome) bool {
	return len(outcome.State.Bytes) == 0 && !outcome.State.Programmed && !outcome.Acknowledged
}

func recordName(record ftlmappingrecord.Record) string {
	if record.Kind == ftlmappingrecord.Publish {
		return "Publish"
	}
	return "Lose"
}

func cutName(cut nandpageprogramcuts.Cut) string {
	switch cut.Kind {
	case nandpageprogramcuts.BeforeAccept:
		return "BeforeAccept"
	case nandpageprogramcuts.AfterPrefix:
		return "AfterPrefix-" + strconv.Itoa(cut.PrefixBytes)
	case nandpageprogramcuts.AfterMedia:
		return "AfterMedia"
	default:
		return "Complete"
	}
}
