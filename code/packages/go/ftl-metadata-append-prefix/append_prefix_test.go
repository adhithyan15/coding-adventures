package ftlmetadataappendprefix

import (
	"bytes"
	"reflect"
	"testing"

	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const pageSize = ftlmappingrecord.FrameSize + 1

func TestActualNANDPrefixTransitionsAcrossRecordFamilies(t *testing.T) {
	erased := observePage(t, erasedPage())
	spent := programObservation(t, mappingObservation(1, 0, 8), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	firstMapping := programObservation(t, mappingObservation(1, 0, 8), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	secondIntent := programObservation(t, intentObservation(2, 3, []bool{true, false, true, false}), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	conflictingIntent := programObservation(t, intentObservation(2, 3, []bool{true, true, true, false}), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})

	var state Progress
	steps := []struct {
		name       string
		slot       ftlmetadatarecordslot.Observation
		want       Outcome
		wantErr    error
		wantSeq    uint64
		wantHasSeq bool
		wantErased bool
	}{
		{"first erased slot", erased, FirstErased, nil, 0, false, true},
		{"later erased tail", erased, ErasedTail, nil, 0, false, true},
	}
	for _, step := range steps {
		before := state
		next, outcome, err := Admit(state, step.slot)
		if err != step.wantErr || outcome != step.want {
			t.Fatalf("%s: progress=%+v outcome=%v err=%v", step.name, next, outcome, err)
		}
		if step.wantErr != nil && next != before {
			t.Fatalf("%s refusal changed progress: before=%+v after=%+v", step.name, before, next)
		}
		state = next
	}

	state = Progress{}
	steps = []struct {
		name       string
		slot       ftlmetadatarecordslot.Observation
		want       Outcome
		wantErr    error
		wantSeq    uint64
		wantHasSeq bool
		wantErased bool
	}{
		{"spent before first erase", spent, Spent, nil, 0, false, false},
		{"committed mapping accepted", firstMapping, Accepted, nil, 1, true, false},
		{"exact mapping retry", firstMapping, Duplicate, nil, 1, true, false},
		{"mixed-family intent accepted", secondIntent, Accepted, nil, 2, true, false},
		{"exact intent retry", secondIntent, Duplicate, nil, 2, true, false},
		{"first erased slot", erased, FirstErased, nil, 2, true, true},
		{"later erased tail", erased, ErasedTail, nil, 2, true, true},
		{"spent after hole", spent, 0, ErrAppendPosition, 2, true, true},
		{"committed after hole", secondIntent, 0, ErrAppendPosition, 2, true, true},
		{"conflicting committed after hole", conflictingIntent, 0, ErrAppendPosition, 2, true, true},
	}
	for _, step := range steps {
		t.Run(step.name, func(t *testing.T) {
			before := state
			next, outcome, err := Admit(state, step.slot)
			if err != step.wantErr || outcome != step.want {
				t.Fatalf("progress=%+v outcome=%v err=%v; want outcome=%v err=%v", next, outcome, err, step.want, step.wantErr)
			}
			if step.wantErr != nil {
				if next != before || outcome != (Outcome(0)) {
					t.Fatalf("refusal changed state or outcome: before=%+v after=%+v outcome=%v", before, next, outcome)
				}
			} else {
				state = next
				sequence, ok := state.Cursor.LastSequence()
				if sequence != step.wantSeq || ok != step.wantHasSeq || state.SeenErased != step.wantErased {
					t.Fatalf("result cursor=%d/%t seen=%t; want %d/%t/%t", sequence, ok, state.SeenErased, step.wantSeq, step.wantHasSeq, step.wantErased)
				}
			}
		})
	}
}

func TestAppendPositionPrecedesCursorShapeAndRankErrors(t *testing.T) {
	row := programObservation(t, mappingObservation(1, 0, 8), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	cursor, outcome, err := ftlmetadatareplayorder.Admit(ftlmetadatareplayorder.Cursor{}, row)
	if err != nil || outcome.Kind != ftlmetadatareplayorder.Accepted {
		t.Fatalf("seed cursor: %+v %v", outcome, err)
	}
	before := Progress{Cursor: cursor}
	erased := observePage(t, erasedPage())
	afterHole, marker, err := Admit(before, erased)
	if err != nil || marker != FirstErased {
		t.Fatalf("first hole: %+v %v", marker, err)
	}
	for _, test := range []struct {
		name string
		slot ftlmetadatarecordslot.Observation
	}{
		{"same-rank conflict", programObservation(t, mappingObservation(1, 1, 8), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})},
		{"sequence gap", programObservation(t, mappingObservation(4, 0, 8), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})},
		{"invalid committed shape", ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.NoRecord}},
		{"spent slot", programObservation(t, mappingObservation(2, 0, 9), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})},
	} {
		t.Run(test.name, func(t *testing.T) {
			next, got, gotErr := Admit(afterHole, test.slot)
			if gotErr != ErrAppendPosition || got != (Outcome(0)) || next != afterHole {
				t.Fatalf("post-hole result=%+v/%v/%v; want exact prior/zero/append-position", next, got, gotErr)
			}
		})
	}
	unknown := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.SlotState(255)}
	if next, got, gotErr := Admit(afterHole, unknown); gotErr != ErrSlotState || got != 0 || next != afterHole {
		t.Fatalf("unknown state after hole = %+v/%v/%v", next, got, gotErr)
	}
}

func TestCursorAdmissionErrorsArePreservedBeforeHole(t *testing.T) {
	first := mappingObservation(1, 0, 8)
	cursor, outcome, err := ftlmetadatareplayorder.Admit(ftlmetadatareplayorder.Cursor{}, first)
	if err != nil || outcome.Kind != ftlmetadatareplayorder.Accepted {
		t.Fatal(err)
	}
	before := Progress{Cursor: cursor}
	for _, test := range []struct {
		name string
		slot ftlmetadatarecordslot.Observation
		want error
	}{
		{"same-rank different identity", mappingObservation(1, 1, 8), ftlmetadatareplayorder.ErrConflict},
		{"rank gap", mappingObservation(3, 1, 9), ftlmetadatareplayorder.ErrGap},
		{"codec error", mappingObservation(0, 1, 9), ftlmappingrecord.ErrSequence},
		{"invalid record shape", ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.NoRecord}, ftlmetadatareplayorder.ErrShape},
	} {
		t.Run(test.name, func(t *testing.T) {
			next, got, gotErr := Admit(before, test.slot)
			if gotErr != test.want || got != 0 || next != before {
				t.Fatalf("result=%+v/%v/%v; want exact prior/zero/%v", next, got, gotErr, test.want)
			}
		})
	}
}

func TestRestoredCursorDuplicateConflictAndUnsignedExtremes(t *testing.T) {
	maximum := ^uint64(0)
	maxMapping := mappingObservation(maximum, 4, 8)
	cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(maxMapping)
	if err != nil {
		t.Fatal(err)
	}
	before := Progress{Cursor: cursor}
	committedMaximum := programObservation(t, maxMapping, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if next, got, gotErr := Admit(before, committedMaximum); gotErr != nil || got != Duplicate || next != before {
		t.Fatalf("max exact retry = %+v/%v/%v", next, got, gotErr)
	}
	for _, test := range []struct {
		name string
		slot ftlmetadatarecordslot.Observation
		want error
	}{
		{"max sequence conflict", mappingObservation(maximum, 5, 8), ftlmetadatareplayorder.ErrConflict},
		{"older than maximum", mappingObservation(maximum-1, 4, 8), ftlmetadatareplayorder.ErrOlder},
	} {
		next, got, gotErr := Admit(before, test.slot)
		if gotErr != test.want || got != 0 || next != before {
			t.Fatalf("%s = %+v/%v/%v", test.name, next, got, gotErr)
		}
	}

	maxIntent := intentObservation(maximum, 9, []bool{true, false, true, false})
	maxIntent.EraseIntent.CompletedErases = ftleraseintentrecord.MaxCompletedErases
	maxIntentCursor, err := ftlmetadatareplayorder.RestoreCheckpoint(maxIntent)
	if err != nil {
		t.Fatal(err)
	}
	maxIntentBefore := Progress{Cursor: maxIntentCursor}
	physicalIntent := programObservation(t, maxIntent, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if next, got, gotErr := Admit(maxIntentBefore, physicalIntent); gotErr != nil || got != Duplicate || next != maxIntentBefore {
		t.Fatalf("max mixed intent exact retry = %+v/%v/%v", next, got, gotErr)
	}
}

func TestUnknownSlotStateIsNamedRefusal(t *testing.T) {
	before := Progress{}
	unknown := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.SlotState(255)}
	if next, got, err := Admit(before, unknown); err != ErrSlotState || got != 0 || next != before {
		t.Fatalf("unknown physical state = %+v/%v/%v", next, got, err)
	}
}

func TestCleanSpentPrefixControl(t *testing.T) {
	spent := programObservation(t, mappingObservation(1, 0, 8), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	before := Progress{}
	next, got, err := Admit(before, spent)
	if err != nil || got != Spent || next != before {
		t.Fatalf("spent page must not advance cursor: %+v outcome=%v err=%v", next, got, err)
	}
}

func TestCleanProgrammedAfterHoleControl(t *testing.T) {
	before := Progress{SeenErased: true}
	committed := programObservation(t, mappingObservation(1, 0, 8), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	next, got, err := Admit(before, committed)
	if err != ErrAppendPosition || got != 0 || next != before {
		t.Fatalf("programmed slot after first erased must be refused: %+v outcome=%v err=%v", next, got, err)
	}
}

type oracle struct {
	state   Progress
	seq     uint64
	hasLast bool
	last    ftlmetadatarecordslot.Observation
}

func (model oracle) admit(slot ftlmetadatarecordslot.Observation) (oracle, Outcome, error) {
	switch slot.State {
	case ftlmappingrecordpage.Erased:
		if model.state.SeenErased {
			return model, ErasedTail, nil
		}
		model.state.SeenErased = true
		return model, FirstErased, nil
	case ftlmappingrecordpage.Spent:
		if model.state.SeenErased {
			return model, 0, ErrAppendPosition
		}
		return model, Spent, nil
	case ftlmappingrecordpage.Committed:
		if model.state.SeenErased {
			return model, 0, ErrAppendPosition
		}
		sequence := slot.Mapping.Sequence
		if slot.Family == ftlmetadatarecordslot.EraseIntent {
			sequence = slot.EraseIntent.Sequence
		}
		if !model.hasLast {
			if sequence != 1 {
				return model, 0, ftlmetadatareplayorder.ErrGap
			}
			model.seq, model.hasLast, model.last = sequence, true, slot
			cursor, _ := ftlmetadatareplayorder.RestoreCheckpoint(slot)
			model.state.Cursor = cursor
			return model, Accepted, nil
		}
		switch {
		case sequence == model.seq:
			if reflect.DeepEqual(slot, model.last) {
				return model, Duplicate, nil
			}
			return model, 0, ftlmetadatareplayorder.ErrConflict
		case sequence < model.seq:
			return model, 0, ftlmetadatareplayorder.ErrOlder
		case model.seq < ^uint64(0) && sequence == model.seq+1:
			model.seq, model.last = sequence, slot
			cursor, _ := ftlmetadatareplayorder.RestoreCheckpoint(slot)
			model.state.Cursor = cursor
			return model, Accepted, nil
		default:
			return model, 0, ftlmetadatareplayorder.ErrGap
		}
	default:
		return model, 0, ErrSlotState
	}
}

func TestBoundedTranscriptMatchesIndependentAppendModel(t *testing.T) {
	rows := []ftlmetadatarecordslot.Observation{
		programObservation(t, mappingObservation(1, 0, 8), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}),
		programObservation(t, mappingObservation(1, 1, 8), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}),
		programObservation(t, intentObservation(2, 3, []bool{true, false, true, false}), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}),
		programObservation(t, mappingObservation(4, 2, 9), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}),
		programObservation(t, mappingObservation(3, 1, 9), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}),
		programObservation(t, intentObservation(5, 4, []bool{false, true, false, true}), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}),
		programObservation(t, mappingObservation(^uint64(0), 2, 10), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}),
	}
	transcripts := [][]ftlmetadatarecordslot.Observation{
		{rows[0], rows[0], rows[2], observePage(t, erasedPage()), observePage(t, erasedPage())},
		{programObservation(t, mappingObservation(1, 0, 8), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0}), rows[0], observePage(t, erasedPage())},
		{rows[0], rows[2], rows[3]},
		{rows[0], rows[2], rows[4]},
		{rows[0], rows[2], observePage(t, erasedPage()), rows[2]},
		{rows[6], rows[6], rows[0]},
		{ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.SlotState(99)}, rows[0]},
	}
	for transcriptIndex, transcript := range transcripts {
		var actual Progress
		model := oracle{}
		for slotIndex, slot := range transcript {
			before := actual
			wantModel, wantOutcome, wantErr := model.admit(slot)
			got, gotOutcome, gotErr := Admit(actual, slot)
			if gotErr != wantErr || gotOutcome != wantOutcome {
				t.Fatalf("transcript %d slot %d got=%+v/%v/%v want=%+v/%v/%v", transcriptIndex, slotIndex, got, gotOutcome, gotErr, wantModel.state, wantOutcome, wantErr)
			}
			if gotErr != nil && got != before {
				t.Fatalf("transcript %d slot %d refusal mutated: before=%+v after=%+v", transcriptIndex, slotIndex, before, got)
			}
			if got != wantModel.state {
				t.Fatalf("transcript %d slot %d progress=%+v want=%+v", transcriptIndex, slotIndex, got, wantModel.state)
			}
			actual, model = got, wantModel
		}
	}
}

func FuzzAdmit(f *testing.F) {
	for _, seed := range [][]byte{
		{2, 10, 19, 0, 9},
		{0x80, 42, 42, 0, 10},
		{11, 18, 25, 3, 33},
		{1, 3, 4, 5, 6, 7},
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) == 0 {
			return
		}
		if len(input) > 8 {
			input = input[:8]
		}
		model := oracle{}
		var actual Progress
		start := 0
		if input[0]&0x80 != 0 {
			start = 1
			row := programObservation(t, mappingObservation(5, 1, 9), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
			cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(row)
			if err != nil {
				t.Fatal(err)
			}
			actual = Progress{Cursor: cursor}
			model = oracle{state: actual, seq: 5, hasLast: true, last: row}
		}
		for _, event := range input[start:] {
			slot := fuzzObservation(t, event)
			want, wantOutcome, wantErr := model.admit(slot)
			before := actual
			got, gotOutcome, gotErr := Admit(actual, slot)
			if gotErr != wantErr || gotOutcome != wantOutcome || got != want.state {
				t.Fatalf("event %#02x: got=%+v/%v/%v; want=%+v/%v/%v", event, got, gotOutcome, gotErr, want.state, wantOutcome, wantErr)
			}
			if gotErr != nil && got != before {
				t.Fatalf("event %#02x changed state on refusal", event)
			}
			actual, model = got, want
		}
	})
}

func fuzzObservation(t testing.TB, event byte) ftlmetadatarecordslot.Observation {
	t.Helper()
	switch event & 7 {
	case 0:
		return observePage(t, erasedPage())
	case 1:
		return programObservation(t, mappingObservation(1, 0, 8), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	case 2, 4:
		sequence := uint64((event>>3)&7) + 1
		variant := int64(event >> 6)
		return programObservation(t, mappingObservation(sequence, variant, variant+1), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	case 3, 5:
		sequence := uint64((event>>3)&7) + 1
		variant := int64(event >> 6)
		stale := []bool{true, variant&1 != 0, false, false}
		return programObservation(t, intentObservation(sequence, variant, stale), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	default:
		return ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.SlotState(255)}
	}
}

func mappingObservation(sequence uint64, logical, physical int64) ftlmetadatarecordslot.Observation {
	return ftlmetadatarecordslot.Observation{
		State:   ftlmappingrecordpage.Committed,
		Family:  ftlmetadatarecordslot.Mapping,
		Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: sequence, Logical: logical, Physical: physical},
	}
}

func intentObservation(sequence uint64, block int64, stale []bool) ftlmetadatarecordslot.Observation {
	return ftlmetadatarecordslot.Observation{
		State:       ftlmappingrecordpage.Committed,
		Family:      ftlmetadatarecordslot.EraseIntent,
		EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: sequence, Block: block, CompletedErases: 2, Stale: append([]bool(nil), stale...)},
	}
}

func programObservation(t testing.TB, observation ftlmetadatarecordslot.Observation, cut nandpageprogramcuts.Cut) ftlmetadatarecordslot.Observation {
	t.Helper()
	var payload []byte
	switch observation.Family {
	case ftlmetadatarecordslot.Mapping:
		encoded, err := ftlmappingrecordpage.EncodeSlot(observation.Mapping)
		if err != nil {
			t.Fatalf("encode mapping: %v", err)
		}
		payload = encoded[:]
	case ftlmetadatarecordslot.EraseIntent:
		encoded, err := ftlmetadatarecordslot.EncodeEraseIntentSlot(observation.EraseIntent)
		if err != nil {
			t.Fatalf("encode intent: %v", err)
		}
		payload = encoded[:]
	default:
		t.Fatalf("unsupported test family %d", observation.Family)
	}
	outcome, err := nandpageprogramcuts.Apply(pageSize, erasedPage(), payload, cut)
	if err != nil {
		t.Fatalf("apply program cut: %v", err)
	}
	actual, err := ftlmetadatarecordslot.Inspect(outcome.State)
	if err != nil {
		t.Fatalf("inspect program cut: %v", err)
	}
	return actual
}

func observePage(t testing.TB, page nandpageprogramcuts.PageState) ftlmetadatarecordslot.Observation {
	t.Helper()
	observation, err := ftlmetadatarecordslot.Inspect(page)
	if err != nil {
		t.Fatalf("inspect physical slot: %v", err)
	}
	return observation
}

func erasedPage() nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, pageSize)}
}
