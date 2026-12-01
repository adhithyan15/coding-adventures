package ftlmappingreplaysequence

import (
	"math/rand"
	"testing"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
)

func TestExhaustiveShortHistories(t *testing.T) {
	alphabet := replayAlphabet()
	transitions := 0
	for length := 0; length <= 4; length++ {
		historyCount := 1
		for range length {
			historyCount *= len(alphabet)
		}
		for encoded := 0; encoded < historyCount; encoded++ {
			sequence := encoded
			model := modelCursor{}
			actual := Cursor{}
			for step := 0; step < length; step++ {
				command := alphabet[sequence%len(alphabet)]
				sequence /= len(alphabet)
				beforeModel, beforeActual := model, actual
				wantModel, wantKind, wantErr := stepModel(model, command)
				next, outcome, err := Admit(actual, command)
				if err != wantErr || outcome.Kind != wantKind {
					t.Fatalf("history len=%d index=%d step=%d record=%+v: got %d/%v want %d/%v", length, encoded, step, command, outcome.Kind, err, wantKind, wantErr)
				}
				if err != nil {
					if next != beforeActual || model != beforeModel {
						t.Fatalf("refusal changed cursor at len=%d index=%d step=%d", length, encoded, step)
					}
				} else {
					actual = next
					model = wantModel
				}
				compareCursor(t, actual, model)
				transitions++
			}
		}
	}
	if transitions != 18056 {
		t.Fatalf("checked %d transitions, want 18056", transitions)
	}
}

func TestSequenceOutcomeAndRefusalKinds(t *testing.T) {
	first := publish(1, 4, 8)
	second := publish(2, 5, 9)
	conflict := publish(1, 7, 8)
	older := publish(1, 4, 8)
	gap := publish(3, 6, 10)

	cursor, outcome, err := Admit(Cursor{}, first)
	if err != nil || outcome.Kind != Accepted {
		t.Fatalf("first admission: %d/%v", outcome.Kind, err)
	}
	accepted := cursor
	cursor, outcome, err = Admit(cursor, first)
	if err != nil || outcome.Kind != Duplicate || cursor != accepted {
		t.Fatalf("exact duplicate: got %d/%v", outcome.Kind, err)
	}
	for _, test := range []struct {
		name   string
		record ftlmappingrecord.Record
		want   error
	}{
		{"conflict", conflict, ErrConflict},
		{"gap", gap, ErrGap},
	} {
		t.Run(test.name, func(t *testing.T) {
			next, gotOutcome, gotErr := Admit(accepted, test.record)
			if gotErr != test.want || gotOutcome != (Outcome{}) || next != accepted {
				t.Fatalf("%s: got cursor=%+v outcome=%+v err=%v", test.name, next, gotOutcome, gotErr)
			}
		})
	}
	advanced, outcome, err := Admit(accepted, second)
	if err != nil || outcome.Kind != Accepted {
		t.Fatalf("next sequence: %d/%v", outcome.Kind, err)
	}
	if next, got, gotErr := Admit(advanced, older); gotErr != ErrOlder || got != (Outcome{}) || next != advanced {
		t.Fatalf("older record: cursor=%+v outcome=%+v err=%v", next, got, gotErr)
	}
	if next, got, gotErr := Admit(Cursor{}, second); gotErr != ErrGap || got != (Outcome{}) || next != (Cursor{}) {
		t.Fatalf("non-one initial sequence: cursor=%+v outcome=%+v err=%v", next, got, gotErr)
	}
}

func TestZeroCursorIsEmpty(t *testing.T) {
	if record, ok := (Cursor{}).Last(); ok || record != (ftlmappingrecord.Record{}) {
		t.Fatalf("zero cursor Last=%+v/%t", record, ok)
	}
}

func TestCodecRefusalPrecedesSequenceClassification(t *testing.T) {
	base := publish(3, 3, 4)
	cursor, outcome, err := Admit(Cursor{}, publish(1, 1, 1))
	if err != nil || outcome.Kind != Accepted {
		t.Fatal("setup admission failed")
	}
	invalid := []struct {
		record ftlmappingrecord.Record
		want   error
	}{
		{ftlmappingrecord.Record{Kind: 99, Sequence: 2}, ftlmappingrecord.ErrKind},
		{ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 0}, ftlmappingrecord.ErrSequence},
		{ftlmappingrecord.Record{Kind: ftlmappingrecord.Lose, Sequence: 1, PriorPublication: 0}, ftlmappingrecord.ErrPriorPublication},
	}
	for _, test := range invalid {
		next, got, gotErr := Admit(cursor, test.record)
		if gotErr != test.want || got != (Outcome{}) || next != cursor {
			t.Fatalf("codec error precedence for %+v: cursor=%+v outcome=%+v err=%v", test.record, next, got, gotErr)
		}
	}
	if _, _, err = Admit(cursor, base); err != ErrGap {
		t.Fatalf("valid forward gap error=%v", err)
	}
}

func TestMaximumSequenceDoesNotOverflow(t *testing.T) {
	maximum := publish(^uint64(0), 8, 13)
	cursor := Cursor{last: maximum, hasLast: true}
	duplicate, outcome, err := Admit(cursor, maximum)
	if err != nil || outcome.Kind != Duplicate || duplicate != cursor {
		t.Fatalf("maximum exact retry=%+v/%+v/%v", duplicate, outcome, err)
	}
	conflict := maximum
	conflict.Logical++
	if next, got, gotErr := Admit(cursor, conflict); gotErr != ErrConflict || got != (Outcome{}) || next != cursor {
		t.Fatalf("maximum conflict=%+v/%+v/%v", next, got, gotErr)
	}
	older := publish(^uint64(0)-1, 8, 13)
	if next, got, gotErr := Admit(cursor, older); gotErr != ErrOlder || got != (Outcome{}) || next != cursor {
		t.Fatalf("maximum older=%+v/%+v/%v", next, got, gotErr)
	}
}

func TestSeededReplayHistories(t *testing.T) {
	rng := rand.New(rand.NewSource(0xDB05E3A))
	alphabet := replayAlphabet()
	transitions, accepted, duplicates, refused := 0, 0, 0, 0
	for history := 0; history < 256; history++ {
		actual := Cursor{}
		model := modelCursor{}
		for step := 0; step < 32; step++ {
			record := alphabet[rng.Intn(len(alphabet))]
			before := actual
			wantModel, wantKind, wantErr := stepModel(model, record)
			next, outcome, err := Admit(actual, record)
			if err != wantErr || outcome.Kind != wantKind {
				t.Fatalf("history %d step %d got %d/%v want %d/%v", history, step, outcome.Kind, err, wantKind, wantErr)
			}
			if err == nil {
				actual, model = next, wantModel
				switch outcome.Kind {
				case Accepted:
					accepted++
				case Duplicate:
					duplicates++
				default:
					t.Fatalf("unknown success kind %d", outcome.Kind)
				}
			} else {
				refused++
				if next != before {
					t.Fatalf("refusal changed cursor at history %d step %d", history, step)
				}
			}
			compareCursor(t, actual, model)
			transitions++
		}
	}
	if transitions != 8192 || accepted == 0 || duplicates == 0 || refused == 0 {
		t.Fatalf("unexpected counts transitions=%d accepted=%d duplicates=%d refused=%d", transitions, accepted, duplicates, refused)
	}
	t.Logf("seed 0xDB05E3A: %d transitions, %d accepted, %d duplicate, %d refused", transitions, accepted, duplicates, refused)
}

func FuzzAdmitHistories(f *testing.F) {
	for _, commands := range [][]byte{{0, 0, 1, 2, 3, 4}, {1, 4, 4, 2, 7, 5}, {0, 6, 0, 0, 2, 7}} {
		f.Add(commands)
	}
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 1024 {
			return
		}
		alphabet := replayAlphabet()
		actual := Cursor{}
		model := modelCursor{}
		for index, command := range commands {
			record := alphabet[int(command)%len(alphabet)]
			before := actual
			wantModel, wantKind, wantErr := stepModel(model, record)
			next, outcome, err := Admit(actual, record)
			if err != wantErr || outcome.Kind != wantKind {
				t.Fatalf("command %d record=%+v got %d/%v want %d/%v", index, record, outcome.Kind, err, wantKind, wantErr)
			}
			if err == nil {
				actual, model = next, wantModel
			} else if next != before {
				t.Fatalf("refusal changed cursor at command %d", index)
			}
			compareCursor(t, actual, model)
		}
	})
}

type modelCursor struct {
	last    ftlmappingrecord.Record
	hasLast bool
}

func stepModel(cursor modelCursor, record ftlmappingrecord.Record) (modelCursor, OutcomeKind, error) {
	if _, err := ftlmappingrecord.Encode(record); err != nil {
		return cursor, 0, err
	}
	if !cursor.hasLast {
		if record.Sequence != 1 {
			return cursor, 0, ErrGap
		}
		return modelCursor{last: record, hasLast: true}, Accepted, nil
	}
	if record.Sequence == cursor.last.Sequence {
		if record == cursor.last {
			return cursor, Duplicate, nil
		}
		return cursor, 0, ErrConflict
	}
	if record.Sequence < cursor.last.Sequence {
		return cursor, 0, ErrOlder
	}
	if cursor.last.Sequence < ^uint64(0) && record.Sequence-cursor.last.Sequence == 1 {
		return modelCursor{last: record, hasLast: true}, Accepted, nil
	}
	return cursor, 0, ErrGap
}

func compareCursor(t *testing.T, actual Cursor, model modelCursor) {
	t.Helper()
	got, ok := actual.Last()
	if ok != model.hasLast || got != model.last {
		t.Fatalf("cursor=%+v/%t model=%+v/%t", got, ok, model.last, model.hasLast)
	}
}

func replayAlphabet() []ftlmappingrecord.Record {
	return []ftlmappingrecord.Record{
		{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 1, Physical: 3},
		{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 1, Physical: 3},
		{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 2, Physical: 3},
		{Kind: ftlmappingrecord.Publish, Sequence: 2, Logical: 1, Physical: 3},
		{Kind: ftlmappingrecord.Publish, Sequence: 3, Logical: 1, Physical: 5},
		{Kind: ftlmappingrecord.Lose, Sequence: 2, Logical: 1, Physical: 4, PriorPublication: 1},
		{Kind: 0, Sequence: 0},
		{Kind: ftlmappingrecord.Publish, Sequence: 0, Logical: -1, Physical: -1},
	}
}

func publish(sequence uint64, logical, physical int64) ftlmappingrecord.Record {
	return ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: sequence, Logical: logical, Physical: physical}
}
