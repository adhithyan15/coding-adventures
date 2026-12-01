package ftlmetadatareplayorder

import (
	"encoding/binary"
	"encoding/hex"
	"math/rand"
	"reflect"
	"testing"

	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplaysequence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-sequence"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
)

func publish(sequence uint64, logical, physical int64) ftlmetadatarecordslot.Observation {
	return ftlmetadatarecordslot.Observation{
		State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping,
		Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: sequence, Logical: logical, Physical: physical},
	}
}

func lose(sequence uint64, logical, physical int64, prior uint64) ftlmetadatarecordslot.Observation {
	return ftlmetadatarecordslot.Observation{
		State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping,
		Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Lose, Sequence: sequence, Logical: logical, Physical: physical, PriorPublication: prior},
	}
}

func intent(sequence uint64, block int64, stale ...bool) ftlmetadatarecordslot.Observation {
	return ftlmetadatarecordslot.Observation{
		State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent,
		EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: sequence, Block: block, CompletedErases: 4, Stale: append([]bool(nil), stale...)},
	}
}

func TestSequenceOrderingAndExactFrameIdentity(t *testing.T) {
	var cursor Cursor
	if sequence, ok := cursor.LastSequence(); ok || sequence != 0 {
		t.Fatalf("empty cursor LastSequence=%d/%t", sequence, ok)
	}
	first := publish(1, 0, 8)
	var outcome Outcome
	var err error
	cursor, outcome, err = Admit(cursor, first)
	if err != nil || outcome.Kind != Accepted {
		t.Fatalf("first record: outcome=%+v err=%v", outcome, err)
	}
	if sequence, ok := cursor.LastSequence(); !ok || sequence != 1 {
		t.Fatalf("cursor sequence=%d/%t; want 1/true", sequence, ok)
	}
	accepted := cursor
	if next, got, gotErr := Admit(cursor, first); gotErr != nil || got.Kind != Duplicate || next != cursor {
		t.Fatalf("exact duplicate: cursor=%+v outcome=%+v err=%v", next, got, gotErr)
	}

	second := intent(2, 3, true, false, true)
	cursor, outcome, err = Admit(cursor, second)
	if err != nil || outcome.Kind != Accepted {
		t.Fatalf("cross-family successor: outcome=%+v err=%v", outcome, err)
	}
	secondCursor := cursor
	for _, test := range []struct {
		name string
		row  ftlmetadatarecordslot.Observation
		want error
	}{
		{"same family and rank conflict", publish(2, 1, 8), ErrConflict},
		{"other family and rank conflict", intent(2, 3, false, true, true), ErrConflict},
		{"older rank", publish(1, 0, 8), ErrOlder},
		{"sequence gap", publish(4, 2, 9), ErrGap},
	} {
		t.Run(test.name, func(t *testing.T) {
			next, got, gotErr := Admit(secondCursor, test.row)
			if gotErr != test.want || got != (Outcome{}) || next != secondCursor {
				t.Fatalf("%s: cursor=%+v outcome=%+v err=%v; want original/zero/%v", test.name, next, got, gotErr, test.want)
			}
		})
	}
	if next, got, gotErr := Admit(accepted, publish(3, 2, 9)); gotErr != ErrGap || got != (Outcome{}) || next != accepted {
		t.Fatalf("initial stream gap: cursor=%+v outcome=%+v err=%v", next, got, gotErr)
	}
	if next, got, gotErr := Admit(Cursor{}, publish(2, 2, 9)); gotErr != ErrGap || got != (Outcome{}) || next != (Cursor{}) {
		t.Fatalf("first sequence must be one: cursor=%+v outcome=%+v err=%v", next, got, gotErr)
	}
}

func TestEraseIntentMaskIsValueOwned(t *testing.T) {
	mask := []bool{true, false, true, false}
	row := intent(1, 3, mask...)
	// Replace the constructor's copied mask with the caller-owned buffer to
	// prove the cursor does not retain any slice from an observation.
	row.EraseIntent.Stale = mask
	cursor, outcome, err := Admit(Cursor{}, row)
	if err != nil || outcome.Kind != Accepted {
		t.Fatalf("first intent: %+v/%v", outcome, err)
	}
	accepted := cursor
	mask[0] = false
	if next, got, gotErr := Admit(accepted, row); gotErr != ErrConflict || got != (Outcome{}) || next != accepted {
		t.Fatalf("caller-mutated intent mask: cursor=%+v outcome=%+v err=%v", next, got, gotErr)
	}
	row.EraseIntent.Stale[0] = true
	if next, got, gotErr := Admit(accepted, row); gotErr != nil || got.Kind != Duplicate || next != accepted {
		t.Fatalf("restored original mask: cursor=%+v outcome=%+v err=%v", next, got, gotErr)
	}
}

func TestShapeAndCodecPrecedence(t *testing.T) {
	validMapping := publish(2, 1, 1)
	validIntent := intent(2, 0, true)
	for _, test := range []struct {
		name string
		row  ftlmetadatarecordslot.Observation
		want error
	}{
		{"erased slot", ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Erased, Family: ftlmetadatarecordslot.Mapping, Mapping: validMapping.Mapping}, ErrShape},
		{"spent slot", ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Spent, Family: ftlmetadatarecordslot.EraseIntent, EraseIntent: validIntent.EraseIntent}, ErrShape},
		{"unknown family", ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.NoRecord}, ErrShape},
		{"inactive intent scalar", func() ftlmetadatarecordslot.Observation {
			row := publish(2, 1, 1)
			row.EraseIntent.Sequence = 1
			return row
		}(), ErrShape},
		{"inactive intent empty slice is nonzero", func() ftlmetadatarecordslot.Observation {
			row := publish(2, 1, 1)
			row.EraseIntent.Stale = []bool{}
			return row
		}(), ErrShape},
		{"inactive mapping field", func() ftlmetadatarecordslot.Observation {
			row := intent(2, 0, true)
			row.Mapping = ftlmappingrecord.Record{Sequence: 1}
			return row
		}(), ErrShape},
	} {
		t.Run(test.name, func(t *testing.T) {
			before := Cursor{}
			next, outcome, err := Admit(before, test.row)
			if err != test.want || outcome != (Outcome{}) || next != before {
				t.Fatalf("cursor=%+v outcome=%+v err=%v; want original/zero/%v", next, outcome, err, test.want)
			}
		})
	}

	badMapping := publish(0, -1, 0)
	badMapping.Mapping.Kind = 99
	if next, outcome, err := Admit(Cursor{}, badMapping); err != ftlmappingrecord.ErrKind || outcome != (Outcome{}) || next != (Cursor{}) {
		t.Fatalf("mapping codec identity/precedence: %+v/%+v/%v", next, outcome, err)
	}
	badIntent := intent(0, -1, false)
	if next, outcome, err := Admit(Cursor{}, badIntent); err != ftleraseintentrecord.ErrSequence || outcome != (Outcome{}) || next != (Cursor{}) {
		t.Fatalf("intent codec identity/precedence: %+v/%+v/%v", next, outcome, err)
	}
	badGap := publish(2, 1, 1)
	badGap.Mapping.Kind = 99
	if _, _, err := Admit(Cursor{}, badGap); err != ftlmappingrecord.ErrKind {
		t.Fatalf("codec validation must precede empty-stream gap, got %v", err)
	}
}

func TestMaximumSequenceUsesNoOverflowingSuccessor(t *testing.T) {
	maximum := publish(^uint64(0), 9, 12)
	frame, sequence, err := canonicalFrame(maximum)
	if err != nil || sequence != ^uint64(0) {
		t.Fatalf("max record encode: sequence=%d err=%v", sequence, err)
	}
	cursor := Cursor{sequence: sequence, frame: frame, hasLast: true}
	if next, outcome, err := Admit(cursor, maximum); err != nil || outcome.Kind != Duplicate || next != cursor {
		t.Fatalf("maximum duplicate: cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
	conflict := publish(^uint64(0), 9, 13)
	if next, outcome, err := Admit(cursor, conflict); err != ErrConflict || outcome != (Outcome{}) || next != cursor {
		t.Fatalf("maximum conflict: cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
	older := publish(^uint64(0)-1, 9, 12)
	if next, outcome, err := Admit(cursor, older); err != ErrOlder || outcome != (Outcome{}) || next != cursor {
		t.Fatalf("maximum older record: cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
}

func TestZeroCursorRemainsFreshWithoutCheckpointRestore(t *testing.T) {
	var empty Cursor
	if next, outcome, err := Admit(empty, publish(1, 0, 8)); err != nil || outcome.Kind != Accepted || next.sequence != 1 {
		t.Fatalf("zero cursor did not retain fresh-stream rule: cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
}

func TestRestoreCheckpointMatchesUninterruptedMixedHistory(t *testing.T) {
	rows := []ftlmetadatarecordslot.Observation{
		publish(1, 0, 8),
		lose(2, 0, 8, 1),
		intent(3, 2, true, false, true, false),
	}
	var uninterrupted Cursor
	for _, row := range rows {
		next, outcome, err := Admit(uninterrupted, row)
		if err != nil || outcome.Kind != Accepted {
			t.Fatalf("uninterrupted mixed admission=%+v/%v", outcome, err)
		}
		uninterrupted = next
	}
	restored, err := RestoreCheckpoint(rows[len(rows)-1])
	if err != nil || restored != uninterrupted {
		t.Fatalf("restored=%+v err=%v, uninterrupted=%+v", restored, err, uninterrupted)
	}
	if sequence, ok := restored.LastSequence(); !ok || sequence != 3 {
		t.Fatalf("restored last sequence=%d/%t", sequence, ok)
	}
	if next, outcome, err := Admit(restored, rows[len(rows)-1]); err != nil || outcome.Kind != Duplicate || next != restored {
		t.Fatalf("restored exact last frame was not duplicate: cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
	conflict := intent(3, 2, false, true, true, false)
	if next, outcome, err := Admit(restored, conflict); err != ErrConflict || outcome != (Outcome{}) || next != restored {
		t.Fatalf("restored same-rank conflict: cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
	nextRow := publish(4, 1, 12)
	next, outcome, err := Admit(restored, nextRow)
	if err != nil || outcome.Kind != Accepted || next.sequence != 4 {
		t.Fatalf("restored successor: cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
}

func TestRestoreCheckpointPreservesLastSequence(t *testing.T) {
	row := intent(7, 3, true, false, true, false)
	cursor, err := RestoreCheckpoint(row)
	if err != nil {
		t.Fatal(err)
	}
	if sequence, ok := cursor.LastSequence(); !ok || sequence != 7 {
		t.Fatalf("restore rank=%d/%t, want 7/true", sequence, ok)
	}
	next, outcome, err := Admit(cursor, publish(8, 2, 10))
	if err != nil || outcome.Kind != Accepted || next.sequence != 8 {
		t.Fatalf("next mixed rank=%+v/%+v/%v", next, outcome, err)
	}
}

func TestRestoreCheckpointPreservesExactFrameIdentity(t *testing.T) {
	mask := []bool{true, false, true, false}
	row := intent(12, 3, mask...)
	row.EraseIntent.Stale = mask
	cursor, err := RestoreCheckpoint(row)
	if err != nil {
		t.Fatal(err)
	}
	mask[0] = false
	if next, outcome, err := Admit(cursor, row); err != ErrConflict || outcome != (Outcome{}) || next != cursor {
		t.Fatalf("caller mask change did not conflict with retained frame: cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
	mask[0] = true
	if next, outcome, err := Admit(cursor, row); err != nil || outcome.Kind != Duplicate || next != cursor {
		t.Fatalf("restored original frame not duplicate after mask restore: cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
}

func TestRestoreCheckpointPreservesMaximumSequence(t *testing.T) {
	row := publish(^uint64(0), 9, 12)
	cursor, err := RestoreCheckpoint(row)
	if err != nil {
		t.Fatal(err)
	}
	if sequence, ok := cursor.LastSequence(); !ok || sequence != ^uint64(0) {
		t.Fatalf("maximum restored rank=%d/%t", sequence, ok)
	}
	if next, outcome, err := Admit(cursor, row); err != nil || outcome.Kind != Duplicate || next != cursor {
		t.Fatalf("maximum exact retry: cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
	conflict := publish(^uint64(0), 9, 13)
	if next, outcome, err := Admit(cursor, conflict); err != ErrConflict || outcome != (Outcome{}) || next != cursor {
		t.Fatalf("maximum conflicting rank: cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
}

func TestRestoreCheckpointPreservesShapeAndCodecPrecedence(t *testing.T) {
	for _, test := range []struct {
		name string
		row  ftlmetadatarecordslot.Observation
		want error
	}{
		{"zero observation is not a committed checkpoint", ftlmetadatarecordslot.Observation{}, ErrShape},
		{"erased observation with fields is not a committed checkpoint", ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Erased, Family: ftlmetadatarecordslot.Mapping, Mapping: ftlmappingrecord.Record{Sequence: 1}}, ErrShape},
		{"wrong family shape", ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.NoRecord}, ErrShape},
		{"mapping codec error before rank", func() ftlmetadatarecordslot.Observation { row := publish(0, -1, 0); row.Mapping.Kind = 99; return row }(), ftlmappingrecord.ErrKind},
		{"intent codec error before rank", intent(0, -1, false), ftleraseintentrecord.ErrSequence},
	} {
		t.Run(test.name, func(t *testing.T) {
			cursor, err := RestoreCheckpoint(test.row)
			if err != test.want || cursor != (Cursor{}) {
				t.Fatalf("restore=(%+v,%v), want zero cursor and %v", cursor, err, test.want)
			}
		})
	}
}

func TestMappingOnlyMatchesAdmittedSequencePackage(t *testing.T) {
	rows := []ftlmetadatarecordslot.Observation{
		publish(1, 1, 10), publish(1, 2, 10), publish(2, 2, 11),
		lose(3, 2, 0, 2), lose(3, 2, 0, 2), publish(5, 4, 12),
		publish(2, 2, 11), lose(4, 4, 0, 3),
	}
	var mixedCursor Cursor
	var oldCursor ftlmappingreplaysequence.Cursor
	for index, row := range rows {
		before := mixedCursor
		mixedNext, mixedOutcome, mixedErr := Admit(mixedCursor, row)
		oldNext, oldOutcome, oldErr := ftlmappingreplaysequence.Admit(oldCursor, row.Mapping)
		wantMixedErr := error(nil)
		switch oldErr {
		case nil:
		case ftlmappingreplaysequence.ErrConflict:
			wantMixedErr = ErrConflict
		case ftlmappingreplaysequence.ErrOlder:
			wantMixedErr = ErrOlder
		case ftlmappingreplaysequence.ErrGap:
			wantMixedErr = ErrGap
		default:
			t.Fatalf("row %d unexpected mapping-only error: %v", index, oldErr)
		}
		if mixedErr != wantMixedErr || mixedOutcome.Kind != OutcomeKind(oldOutcome.Kind) {
			t.Fatalf("row %d mixed=%+v/%v old=%+v/%v", index, mixedOutcome, mixedErr, oldOutcome, oldErr)
		}
		if mixedErr == nil {
			mixedCursor, oldCursor = mixedNext, oldNext
		} else if mixedNext != before || mixedNext != mixedCursor {
			t.Fatalf("row %d refusal changed mixed cursor", index)
		}
		mixedSeq, mixedHas := mixedCursor.LastSequence()
		oldRecord, oldHas := oldCursor.Last()
		if mixedHas != oldHas || (mixedHas && mixedSeq != oldRecord.Sequence) {
			t.Fatalf("row %d cursor rank differs: %d/%t vs %+v/%t", index, mixedSeq, mixedHas, oldRecord, oldHas)
		}
	}
}

func TestExhaustiveMixedHistoriesAgainstIndependentCursor(t *testing.T) {
	alphabet := mixedAlphabet()
	transitions := 0
	for length := 0; length <= 4; length++ {
		count := 1
		for range length {
			count *= len(alphabet)
		}
		for encoded := 0; encoded < count; encoded++ {
			actual := Cursor{}
			reference := referenceCursor{}
			code := encoded
			for step := 0; step < length; step++ {
				row := alphabet[code%len(alphabet)]
				code /= len(alphabet)
				before := actual
				want, wantKind, wantErr := referenceAdmit(reference, row)
				next, outcome, err := Admit(actual, row)
				if err != wantErr || outcome.Kind != wantKind {
					t.Fatalf("history len=%d id=%d step=%d got=%d/%v want=%d/%v", length, encoded, step, outcome.Kind, err, wantKind, wantErr)
				}
				if err == nil {
					actual, reference = next, want
				} else if next != before || next != actual {
					t.Fatalf("history len=%d id=%d step=%d refusal changed cursor", length, encoded, step)
				}
				compareReference(t, actual, reference)
				transitions++
			}
		}
	}
	if transitions < 10000 {
		t.Fatalf("only %d history transitions were checked", transitions)
	}
}

func TestSeededMixedHistories(t *testing.T) {
	rng := rand.New(rand.NewSource(0xDB05E3B3))
	alphabet := mixedAlphabet()
	actual, reference := Cursor{}, referenceCursor{}
	for history := 0; history < 256; history++ {
		actual, reference = Cursor{}, referenceCursor{}
		for step := 0; step < 40; step++ {
			row := alphabet[rng.Intn(len(alphabet))]
			before := actual
			want, wantKind, wantErr := referenceAdmit(reference, row)
			next, outcome, err := Admit(actual, row)
			if err != wantErr || outcome.Kind != wantKind {
				t.Fatalf("seed history=%d step=%d got=%d/%v want=%d/%v", history, step, outcome.Kind, err, wantKind, wantErr)
			}
			if err == nil {
				actual, reference = next, want
			} else if next != before {
				t.Fatalf("seed history=%d step=%d refusal changed cursor", history, step)
			}
			compareReference(t, actual, reference)
		}
	}
}

func FuzzAdmitMixedHistories(f *testing.F) {
	f.Add([]byte{0, 0, 2, 4, 5, 1, 6})
	f.Add([]byte{4, 3, 3, 0, 7, 2})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 512 {
			return
		}
		alphabet := mixedAlphabet()
		actual, reference := Cursor{}, referenceCursor{}
		for step, command := range commands {
			row := alphabet[int(command)%len(alphabet)]
			before := actual
			want, wantKind, wantErr := referenceAdmit(reference, row)
			next, outcome, err := Admit(actual, row)
			if err != wantErr || outcome.Kind != wantKind {
				t.Fatalf("command %d got=%d/%v want=%d/%v", step, outcome.Kind, err, wantKind, wantErr)
			}
			if err == nil {
				actual, reference = next, want
			} else if next != before {
				t.Fatalf("command %d refusal changed cursor", step)
			}
			compareReference(t, actual, reference)
		}
	})
}

func FuzzRestoreCheckpointMixedSuffix(f *testing.F) {
	f.Add([]byte{1, 2, 3, 4, 5})
	f.Add([]byte{0, 0, 2, 1})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 64 {
			commands = commands[:64]
		}
		var uninterrupted Cursor
		var last ftlmetadatarecordslot.Observation
		for index, command := range commands {
			sequence := uint64(index + 1)
			var row ftlmetadatarecordslot.Observation
			if command&1 == 0 {
				row = publish(sequence, int64(command%8), int64(8+command))
			} else {
				row = intent(sequence, int64(command%8), true, command&2 != 0, command&4 != 0, command&8 != 0)
			}
			next, outcome, err := Admit(uninterrupted, row)
			if err != nil || outcome.Kind != Accepted {
				t.Fatalf("generated uninterrupted command %d: %+v/%v", index, outcome, err)
			}
			uninterrupted = next
			last = row
		}

		if len(commands) == 0 {
			if uninterrupted != (Cursor{}) {
				t.Fatal("empty generated history changed zero cursor")
			}
			return
		}
		restored, err := RestoreCheckpoint(last)
		if err != nil || restored != uninterrupted {
			t.Fatalf("restored=%+v err=%v uninterrupted=%+v", restored, err, uninterrupted)
		}
		if next, outcome, err := Admit(restored, last); err != nil || outcome.Kind != Duplicate || next != restored {
			t.Fatalf("last-frame retry: cursor=%+v outcome=%+v err=%v", next, outcome, err)
		}
		successor := publish(uint64(len(commands)+1), 0, 16)
		restoredNext, restoredOutcome, restoredErr := Admit(restored, successor)
		uninterruptedNext, uninterruptedOutcome, uninterruptedErr := Admit(uninterrupted, successor)
		if restoredErr != uninterruptedErr || restoredOutcome != uninterruptedOutcome || restoredNext != uninterruptedNext {
			t.Fatalf("post-checkpoint successor differs: restored=%+v/%+v/%v uninterrupted=%+v/%+v/%v", restoredNext, restoredOutcome, restoredErr, uninterruptedNext, uninterruptedOutcome, uninterruptedErr)
		}
	})
}

type referenceCursor struct {
	sequence uint64
	row      ftlmetadatarecordslot.Observation
	hasLast  bool
}

func referenceAdmit(cursor referenceCursor, row ftlmetadatarecordslot.Observation) (referenceCursor, OutcomeKind, error) {
	if row.State != ftlmappingrecordpage.Committed {
		return cursor, 0, ErrShape
	}
	var sequence uint64
	switch row.Family {
	case ftlmetadatarecordslot.Mapping:
		if !zeroIntent(row.EraseIntent) {
			return cursor, 0, ErrShape
		}
		sequence = row.Mapping.Sequence
	case ftlmetadatarecordslot.EraseIntent:
		if row.Mapping != (ftlmappingrecord.Record{}) {
			return cursor, 0, ErrShape
		}
		sequence = row.EraseIntent.Sequence
	default:
		return cursor, 0, ErrShape
	}
	if !cursor.hasLast {
		if sequence != 1 {
			return cursor, 0, ErrGap
		}
		return referenceCursor{sequence: sequence, row: cloneObservation(row), hasLast: true}, Accepted, nil
	}
	if sequence == cursor.sequence {
		if sameObservationRecord(row, cursor.row) {
			return cursor, Duplicate, nil
		}
		return cursor, 0, ErrConflict
	}
	if sequence < cursor.sequence {
		return cursor, 0, ErrOlder
	}
	if cursor.sequence < ^uint64(0) && sequence-cursor.sequence == 1 {
		return referenceCursor{sequence: sequence, row: cloneObservation(row), hasLast: true}, Accepted, nil
	}
	return cursor, 0, ErrGap
}

func cloneObservation(row ftlmetadatarecordslot.Observation) ftlmetadatarecordslot.Observation {
	row.EraseIntent.Stale = append([]bool(nil), row.EraseIntent.Stale...)
	return row
}

func sameObservationRecord(left, right ftlmetadatarecordslot.Observation) bool {
	if left.Family != right.Family {
		return false
	}
	switch left.Family {
	case ftlmetadatarecordslot.Mapping:
		return left.Mapping == right.Mapping
	case ftlmetadatarecordslot.EraseIntent:
		return left.EraseIntent.Sequence == right.EraseIntent.Sequence && left.EraseIntent.Block == right.EraseIntent.Block &&
			left.EraseIntent.CompletedErases == right.EraseIntent.CompletedErases && reflect.DeepEqual(left.EraseIntent.Stale, right.EraseIntent.Stale)
	default:
		return false
	}
}

func compareReference(t *testing.T, actual Cursor, expected referenceCursor) {
	t.Helper()
	gotSequence, gotPresent := actual.LastSequence()
	if gotPresent != expected.hasLast || (gotPresent && gotSequence != expected.sequence) {
		t.Fatalf("cursor rank=%d/%t; want %d/%t", gotSequence, gotPresent, expected.sequence, expected.hasLast)
	}
}

func mixedAlphabet() []ftlmetadatarecordslot.Observation {
	return []ftlmetadatarecordslot.Observation{
		publish(1, 1, 10), publish(1, 2, 10), publish(2, 2, 11), publish(3, 3, 12),
		intent(1, 3, true, false), intent(2, 3, true, false), intent(2, 3, false, true),
		{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.NoRecord},
	}
}

func TestNextSequenceReturnsOneAndOrdinarySuccessor(t *testing.T) {
	var cursor Cursor
	if next, err := cursor.NextSequence(); next != 1 || err != nil {
		t.Fatalf("empty next=%d err=%v, want 1/nil", next, err)
	}
	first := publish(1, 0, 8)
	nextCursor, outcome, err := Admit(cursor, first)
	if err != nil || outcome.Kind != Accepted || nextCursor == cursor {
		t.Fatalf("first publish outcome=%+v err=%v", outcome, err)
	}
	cursor = nextCursor
	if next, err := cursor.NextSequence(); next != 2 || err != nil {
		t.Fatalf("next after mapping=%d err=%v, want 2/nil", next, err)
	}
	second := intent(2, 3, true, false)
	nextCursor, outcome, err = Admit(cursor, second)
	if err != nil || outcome.Kind != Accepted || nextCursor.sequence != 2 {
		t.Fatalf("mixed intent outcome=%+v cursor=%+v err=%v", outcome, nextCursor, err)
	}
	if next, err := nextCursor.NextSequence(); next != 3 || err != nil {
		t.Fatalf("next after intent=%d err=%v, want 3/nil", next, err)
	}
}

func TestNextSequenceExhaustionBoundaryAndWrappedRefusal(t *testing.T) {
	const maximum = ^uint64(0)
	penultimateFrame, err := RestoreCheckpoint(publish(maximum-2, 4, 20))
	if err != nil {
		t.Fatalf("restore before penultimate rank: %v", err)
	}
	if next, err := penultimateFrame.NextSequence(); next != maximum-1 || err != nil {
		t.Fatalf("penultimate next=%d err=%v, want %d/nil", next, err, maximum-1)
	}
	penultimate, outcome, err := Admit(penultimateFrame, intent(maximum-1, 3, true, false))
	if err != nil || outcome.Kind != Accepted {
		t.Fatalf("admit penultimate intent outcome=%+v err=%v", outcome, err)
	}
	if next, err := penultimate.NextSequence(); next != maximum || err != nil {
		t.Fatalf("last legal next=%d err=%v, want MaxUint64/nil", next, err)
	}

	lastRecord := publish(maximum, 4, 21)
	last, outcome, err := Admit(penultimate, lastRecord)
	if err != nil || outcome.Kind != Accepted {
		t.Fatalf("admit final mapping outcome=%+v err=%v", outcome, err)
	}
	before := last
	if next, err := last.NextSequence(); next != 0 || err != ErrSequenceExhausted {
		t.Fatalf("exhausted next=%d err=%v, want 0/ErrSequenceExhausted", next, err)
	}
	if next, outcome, err := Admit(last, lastRecord); err != nil || outcome.Kind != Duplicate || next != before {
		t.Fatalf("final exact retry cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
	if next, outcome, err := Admit(last, publish(maximum, 4, 22)); err != ErrConflict || outcome != (Outcome{}) || next != before {
		t.Fatalf("final conflict cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
	if next, outcome, err := Admit(last, publish(0, 4, 21)); err != ftlmappingrecord.ErrSequence || outcome != (Outcome{}) || next != before {
		t.Fatalf("wrapped zero sequence cursor=%+v outcome=%+v err=%v", next, outcome, err)
	}
}

func FuzzNextSequenceAndAdmission(f *testing.F) {
	f.Add([]byte{0})
	f.Add([]byte{1, 255, 2, 3})
	f.Add([]byte{0xff, 0xfe})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 64 {
			commands = commands[:64]
		}
		for index, command := range commands {
			var rank uint64
			if command&0x80 != 0 {
				rank = ^uint64(0) - uint64(command&0x03)
			} else {
				rank = uint64(command) + 1
			}
			var row ftlmetadatarecordslot.Observation
			if command&1 == 0 {
				row = publish(rank, int64(index%4), int64(8+index))
			} else {
				row = intent(rank, int64(index%4), true, command&2 != 0, command&4 != 0, command&8 != 0)
			}
			cursor, err := RestoreCheckpoint(row)
			if err != nil {
				t.Fatalf("step=%d restore rank=%d: %v", index, rank, err)
			}
			before := cursor
			expected := rank + 1
			if rank == ^uint64(0) {
				expected = 0
				if next, err := cursor.NextSequence(); next != 0 || err != ErrSequenceExhausted {
					t.Fatalf("step=%d exhausted next=%d err=%v", index, next, err)
				}
				if next, outcome, err := Admit(cursor, row); err != nil || outcome.Kind != Duplicate || next != before {
					t.Fatalf("step=%d final duplicate=%+v/%+v/%v", index, next, outcome, err)
				}
				continue
			}
			next, err := cursor.NextSequence()
			if err != nil || next != expected {
				t.Fatalf("step=%d next=%d err=%v want=%d", index, next, err, expected)
			}
			var successor ftlmetadatarecordslot.Observation
			if command&1 == 0 {
				successor = publish(expected, int64(index%4), int64(16+index))
			} else {
				successor = intent(expected, int64(index%4), true, command&2 == 0, command&4 != 0, command&8 == 0)
			}
			admitted, outcome, err := Admit(cursor, successor)
			if err != nil || outcome.Kind != Accepted || admitted.sequence != expected {
				t.Fatalf("step=%d successor=%+v outcome=%+v err=%v want rank=%d", index, admitted, outcome, err, expected)
			}
			if expected == ^uint64(0) {
				if next, err := admitted.NextSequence(); next != 0 || err != ErrSequenceExhausted {
					t.Fatalf("step=%d following exhausted next=%d err=%v", index, next, err)
				}
			} else if next, err := admitted.NextSequence(); err != nil || next != expected+1 {
				t.Fatalf("step=%d following next=%d err=%v want=%d", index, next, err, expected+1)
			}
		}
	})
}

const (
	pinnedFTLMPublish   = "46544c4d0101000001000000000000000000000000000000000000000000000000000000000000000000000000000000ea9f4434"
	pinnedFTLENinePage  = "46544c450101090008070605040302010300000000000000070605040302010081010000000000000000000000000000f9c9db33"
	pinnedFTLRMinimum   = "46544c520100000101000000000000000200000000000000000000000000000001000000000000000000000000000000a8b77515"
	pinnedFTLRMaximum   = "46544c5201017f80ffffffffffffffffffffffffffffffffffffffffffff1f00010000000000000000000000000000800024147c"
	pinnedFTLRUnaligned = "46544c520101050908070605040302018877665544332211070605040302010081010000000000000000000000000000a7fb1ec0"
)

func TestAdmitValidatedFramePinnedFamiliesAndTypedParity(t *testing.T) {
	ftlm := pinnedFrame(t, pinnedFTLMPublish)
	ftle := pinnedFrame(t, pinnedFTLENinePage)
	ftlr := pinnedFrame(t, pinnedFTLRMinimum)
	ftlrUnaligned := pinnedFrame(t, pinnedFTLRUnaligned)
	for name, frame := range map[string][canonicalFrameSize]byte{"FTLM": ftlm, "FTLE": ftle, "FTLR": ftlr, "FTLR unaligned": ftlrUnaligned} {
		if got := binary.LittleEndian.Uint64(frame[8:16]); got == 0 {
			t.Fatalf("pinned %s has zero sequence", name)
		}
		if got := bitwiseFrameCRC(frame[:48]); got != binary.LittleEndian.Uint32(frame[48:52]) {
			t.Fatalf("pinned %s CRC=%08x want %08x", name, binary.LittleEndian.Uint32(frame[48:52]), got)
		}
	}

	cursor, outcome, err := AdmitValidatedFrame(Cursor{}, ftlr)
	if err != nil || outcome.Kind != Accepted || cursor.sequence != 1 || cursor.frame != ftlr {
		t.Fatalf("empty + FTLR rank one = %#v,%v,%v", cursor, outcome, err)
	}
	if next, duplicate, err := AdmitValidatedFrame(cursor, ftlr); err != nil || duplicate.Kind != Duplicate || next != cursor {
		t.Fatalf("exact FTLR retry = %#v,%v,%v", next, duplicate, err)
	}
	if next, conflict, err := AdmitValidatedFrame(cursor, ftlm); err != ErrConflict || conflict != (Outcome{}) || next != cursor {
		t.Fatalf("same-rank FTLM/FTLR conflict = %#v,%v,%v", next, conflict, err)
	}

	ftleSequence := binary.LittleEndian.Uint64(ftle[8:16])
	restored, err := RestoreValidatedFrame(ftle)
	if err != nil || restored.sequence != ftleSequence || restored.frame != ftle {
		t.Fatalf("restore FTLE = %#v,%v", restored, err)
	}
	if next, conflict, err := AdmitValidatedFrame(restored, ftlrUnaligned); err != ErrConflict || conflict != (Outcome{}) || next != restored {
		t.Fatalf("same-rank FTLE/FTLR conflict = %#v,%v,%v", next, conflict, err)
	}
	if next, older, err := AdmitValidatedFrame(restored, ftlr); err != ErrOlder || older != (Outcome{}) || next != restored {
		t.Fatalf("older FTLR = %#v,%v,%v", next, older, err)
	}
	gapFrame := ftlrAtSequence(ftlr, ftleSequence+2, 0)
	if next, gap, err := AdmitValidatedFrame(restored, gapFrame); err != ErrGap || gap != (Outcome{}) || next != restored {
		t.Fatalf("FTLR gap = %#v,%v,%v", next, gap, err)
	}

	mappingObservation := publish(1, 0, 0)
	mappingFrame, mappingSequence, err := canonicalFrame(mappingObservation)
	if err != nil || mappingSequence != 1 || mappingFrame != ftlm {
		t.Fatalf("FTLM typed fixture mismatch: seq=%d err=%v", mappingSequence, err)
	}
	typedMapping, typedOutcome, typedErr := Admit(Cursor{}, mappingObservation)
	validatedMapping, validatedOutcome, validatedErr := AdmitValidatedFrame(Cursor{}, ftlm)
	if typedMapping != validatedMapping || typedOutcome != validatedOutcome || typedErr != validatedErr {
		t.Fatalf("FTLM typed/validated parity: %#v,%#v,%v versus %#v,%#v,%v", typedMapping, typedOutcome, typedErr, validatedMapping, validatedOutcome, validatedErr)
	}
	typedMappingRestore, typedMappingRestoreErr := RestoreCheckpoint(mappingObservation)
	validatedMappingRestore, validatedMappingRestoreErr := RestoreValidatedFrame(ftlm)
	if typedMappingRestore != validatedMappingRestore || typedMappingRestoreErr != validatedMappingRestoreErr {
		t.Fatalf("FTLM typed/validated restore mismatch: %#v,%v versus %#v,%v", typedMappingRestore, typedMappingRestoreErr, validatedMappingRestore, validatedMappingRestoreErr)
	}
	decodedIntent, err := ftleraseintentrecord.Decode(ftle[:])
	if err != nil {
		t.Fatal(err)
	}
	intentObservation := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent, EraseIntent: decodedIntent}
	typedIntent, typedOutcome, typedErr := Admit(Cursor{}, intentObservation)
	validatedIntent, validatedOutcome, validatedErr := AdmitValidatedFrame(Cursor{}, ftle)
	if typedIntent != validatedIntent || typedOutcome != validatedOutcome || typedErr != validatedErr {
		t.Fatalf("FTLE typed/validated parity: %#v,%#v,%v versus %#v,%#v,%v", typedIntent, typedOutcome, typedErr, validatedIntent, validatedOutcome, validatedErr)
	}
	typedRestore, typedRestoreErr := RestoreCheckpoint(intentObservation)
	validatedRestore, validatedRestoreErr := RestoreValidatedFrame(ftle)
	if typedRestore != validatedRestore || typedRestoreErr != validatedRestoreErr {
		t.Fatalf("FTLE typed/validated restore mismatch: %#v,%v versus %#v,%v", typedRestore, typedRestoreErr, validatedRestore, validatedRestoreErr)
	}
}

func TestValidatedFrameZeroRankPrecedenceAndValueOwnership(t *testing.T) {
	ftlr := pinnedFrame(t, pinnedFTLRMinimum)
	cursor, outcome, err := AdmitValidatedFrame(Cursor{}, ftlr)
	if err != nil || outcome.Kind != Accepted {
		t.Fatalf("initial validated frame = %#v,%v", outcome, err)
	}
	originalCursor := cursor
	zeroRank := ftlr
	binary.LittleEndian.PutUint64(zeroRank[8:16], 0)
	if next, refused, err := AdmitValidatedFrame(cursor, zeroRank); err != ErrShape || refused != (Outcome{}) || next != cursor {
		t.Fatalf("zero-rank admission precedence = %#v,%v,%v", next, refused, err)
	}
	if restored, err := RestoreValidatedFrame(zeroRank); err != ErrShape || restored != (Cursor{}) {
		t.Fatalf("zero-rank restore = %#v,%v", restored, err)
	}
	ftlr[40] ^= 0xff
	if cursor != originalCursor {
		t.Fatal("mutating caller frame changed admitted cursor")
	}
	if next, duplicate, err := AdmitValidatedFrame(cursor, originalCursor.frame); err != nil || duplicate.Kind != Duplicate || next != cursor {
		t.Fatalf("original exact frame retry = %#v,%v,%v", next, duplicate, err)
	}
}

func TestValidatedFrameGapControl(t *testing.T) {
	base := pinnedFrame(t, pinnedFTLRMinimum)
	cursor, err := RestoreValidatedFrame(ftlrAtSequence(base, 1, 0))
	if err != nil {
		t.Fatal(err)
	}
	if next, outcome, err := AdmitValidatedFrame(cursor, ftlrAtSequence(base, 3, 0)); err != ErrGap || outcome != (Outcome{}) || next != cursor {
		t.Fatalf("validated sequence gap: cursor=%#v outcome=%#v err=%v", next, outcome, err)
	}
}

func TestValidatedFrameSameRankControl(t *testing.T) {
	base := pinnedFrame(t, pinnedFTLRMinimum)
	cursor, outcome, err := AdmitValidatedFrame(Cursor{}, base)
	if err != nil || outcome.Kind != Accepted {
		t.Fatalf("validated initial frame: outcome=%#v err=%v", outcome, err)
	}
	conflict := ftlrAtSequence(base, 1, 1)
	if next, outcome, err := AdmitValidatedFrame(cursor, conflict); err != ErrConflict || outcome != (Outcome{}) || next != cursor {
		t.Fatalf("FTLM/FTLE/FTLR same-rank conflict: cursor=%#v outcome=%#v err=%v", next, outcome, err)
	}
}

func TestRestoreValidatedFrameMaximumSequence(t *testing.T) {
	maximum := pinnedFrame(t, pinnedFTLRMaximum)
	cursor, err := RestoreValidatedFrame(maximum)
	if err != nil || cursor.sequence != ^uint64(0) || cursor.frame != maximum {
		t.Fatalf("restore maximum frame: cursor=%#v err=%v", cursor, err)
	}
	if next, err := cursor.NextSequence(); next != 0 || err != ErrSequenceExhausted {
		t.Fatalf("maximum next sequence=%d err=%v", next, err)
	}
	if next, outcome, err := AdmitValidatedFrame(cursor, maximum); err != nil || outcome.Kind != Duplicate || next != cursor {
		t.Fatalf("maximum exact retry: cursor=%#v outcome=%#v err=%v", next, outcome, err)
	}
	conflict := maximum
	conflict[5] ^= 1
	binary.LittleEndian.PutUint32(conflict[48:52], bitwiseFrameCRC(conflict[:48]))
	if next, outcome, err := AdmitValidatedFrame(cursor, conflict); err != ErrConflict || outcome != (Outcome{}) || next != cursor {
		t.Fatalf("maximum same-rank conflict: cursor=%#v outcome=%#v err=%v", next, outcome, err)
	}
}

func TestValidatedFrameMatchesIndependentBoundedModel(t *testing.T) {
	base := pinnedFrame(t, pinnedFTLRMinimum)
	checked := 0
	for priorRank := uint64(0); priorRank <= 12; priorRank++ {
		var before Cursor
		modelBefore := frameCursorModel{}
		if priorRank != 0 {
			prior := ftlrAtSequence(base, priorRank, 0)
			var err error
			before, err = RestoreValidatedFrame(prior)
			if err != nil {
				t.Fatalf("restore rank=%d: %v", priorRank, err)
			}
			modelBefore = frameCursorModel{sequence: priorRank, frame: prior, hasLast: true}
		}
		for inputRank := uint64(0); inputRank <= 15; inputRank++ {
			for bank := uint8(0); bank <= 1; bank++ {
				incoming := ftlrAtSequence(base, inputRank, bank)
				wantCursor, wantOutcome, wantErr := modelFrameAdmit(modelBefore, inputRank, incoming)
				gotCursor, gotOutcome, gotErr := AdmitValidatedFrame(before, incoming)
				if gotCursor != cursorFromFrameModel(wantCursor) || gotOutcome != wantOutcome || gotErr != wantErr {
					t.Fatalf("prior=%d input=%d bank=%d got=%#v,%#v,%v want=%#v,%#v,%v", priorRank, inputRank, bank, gotCursor, gotOutcome, gotErr, wantCursor, wantOutcome, wantErr)
				}
				checked++
			}
		}
	}
	if checked != 13*16*2 {
		t.Fatalf("checked %d bounded frame transitions", checked)
	}
}

func FuzzAdmitValidatedFrame(f *testing.F) {
	f.Add(uint64(0), uint64(1), uint8(0))
	f.Add(uint64(1), uint64(1), uint8(1))
	f.Add(uint64(9), uint64(10), uint8(0))
	f.Add(uint64(9), uint64(11), uint8(1))
	f.Add(^uint64(0), ^uint64(0), uint8(0))
	f.Add(uint64(0), uint64(0), uint8(0))
	base := pinnedFrame(f, pinnedFTLRMinimum)
	f.Fuzz(func(t *testing.T, priorRank, inputRank uint64, choice uint8) {
		var before Cursor
		modelBefore := frameCursorModel{}
		if priorRank != 0 {
			prior := ftlrAtSequence(base, priorRank, choice&1)
			var err error
			before, err = RestoreValidatedFrame(prior)
			if err != nil {
				t.Fatalf("restore nonzero prior rank: %v", err)
			}
			modelBefore = frameCursorModel{sequence: priorRank, frame: prior, hasLast: true}
		}
		bank := choice & 1
		incoming := ftlrAtSequence(base, inputRank, bank)
		wantCursor, wantOutcome, wantErr := modelFrameAdmit(modelBefore, inputRank, incoming)
		gotCursor, gotOutcome, gotErr := AdmitValidatedFrame(before, incoming)
		if gotCursor != cursorFromFrameModel(wantCursor) || gotOutcome != wantOutcome || gotErr != wantErr {
			t.Fatalf("prior=%d incoming=%d bank=%d got=%#v,%#v,%v model=%#v,%#v,%v", priorRank, inputRank, bank, gotCursor, gotOutcome, gotErr, wantCursor, wantOutcome, wantErr)
		}
	})
}

type frameCursorModel struct {
	sequence uint64
	frame    [canonicalFrameSize]byte
	hasLast  bool
}

func modelFrameAdmit(before frameCursorModel, sequence uint64, frame [canonicalFrameSize]byte) (frameCursorModel, Outcome, error) {
	if sequence == 0 {
		return before, Outcome{}, ErrShape
	}
	if !before.hasLast {
		if sequence != 1 {
			return before, Outcome{}, ErrGap
		}
		return frameCursorModel{sequence: sequence, frame: frame, hasLast: true}, Outcome{Kind: Accepted}, nil
	}
	switch {
	case sequence == before.sequence:
		if frame == before.frame {
			return before, Outcome{Kind: Duplicate}, nil
		}
		return before, Outcome{}, ErrConflict
	case sequence < before.sequence:
		return before, Outcome{}, ErrOlder
	case before.sequence < ^uint64(0) && sequence-before.sequence == 1:
		return frameCursorModel{sequence: sequence, frame: frame, hasLast: true}, Outcome{Kind: Accepted}, nil
	default:
		return before, Outcome{}, ErrGap
	}
}

func cursorFromFrameModel(model frameCursorModel) Cursor {
	return Cursor{sequence: model.sequence, frame: model.frame, hasLast: model.hasLast}
}

func pinnedFrame(t testing.TB, encoded string) [canonicalFrameSize]byte {
	t.Helper()
	decoded, err := hex.DecodeString(encoded)
	if err != nil || len(decoded) != canonicalFrameSize {
		t.Fatalf("invalid pinned frame width=%d err=%v", len(decoded), err)
	}
	var frame [canonicalFrameSize]byte
	copy(frame[:], decoded)
	return frame
}

func ftlrAtSequence(base [canonicalFrameSize]byte, sequence uint64, bank uint8) [canonicalFrameSize]byte {
	frame := base
	frame[5] = bank
	binary.LittleEndian.PutUint64(frame[8:16], sequence)
	binary.LittleEndian.PutUint32(frame[48:52], bitwiseFrameCRC(frame[:48]))
	return frame
}

// bitwiseFrameCRC independently reseals test FTLR frames after changing their
// bank or rank. It uses the reflected Castagnoli polynomial directly.
func bitwiseFrameCRC(data []byte) uint32 {
	crc := ^uint32(0)
	for _, value := range data {
		crc ^= uint32(value)
		for bit := 0; bit < 8; bit++ {
			if crc&1 != 0 {
				crc = (crc >> 1) ^ 0x82f63b78
			} else {
				crc >>= 1
			}
		}
	}
	return ^crc
}
