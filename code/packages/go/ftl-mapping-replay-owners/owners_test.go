package ftlmappingreplayowners

import (
	"math/rand"
	"sort"
	"testing"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingreplaysequence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-sequence"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
)

func TestApplyPublishReplaceLoseAndReusePhysicalPage(t *testing.T) {
	state, err := New(3, 6)
	if err != nil {
		t.Fatal(err)
	}
	first := publish(1, 0, 0, 0, 0)
	state, outcome, err := Apply(state, first)
	if err != nil || outcome.Kind != ftlmappingreplaysequence.Accepted {
		t.Fatalf("first publication=%+v/%v", outcome, err)
	}
	firstState := state
	state, outcome, err = Apply(state, first)
	if err != nil || outcome.Kind != ftlmappingreplaysequence.Duplicate || !sameState(state, firstState) {
		t.Fatalf("exact duplicate outcome=%+v err=%v", outcome, err)
	}

	replacement := publish(2, 0, 1, 2, 1)
	state, outcome, err = Apply(state, replacement)
	if err != nil || outcome.Kind != ftlmappingreplaysequence.Accepted {
		t.Fatalf("replacement=%+v/%v", outcome, err)
	}
	want := []Owner{{Logical: 0, Physical: 1, PublicationSequence: 2, CompletedErases: 2}}
	assertOwners(t, state, want)

	lose := loss(3, 0, 1, 2, 2)
	state, outcome, err = Apply(state, lose)
	if err != nil || outcome.Kind != ftlmappingreplaysequence.Accepted {
		t.Fatalf("loss=%+v/%v", outcome, err)
	}
	assertOwners(t, state, nil)

	reuse := publish(4, 2, 1, 4, 0)
	state, outcome, err = Apply(state, reuse)
	if err != nil || outcome.Kind != ftlmappingreplaysequence.Accepted {
		t.Fatalf("reuse after loss=%+v/%v", outcome, err)
	}
	assertOwners(t, state, []Owner{{Logical: 2, Physical: 1, PublicationSequence: 4, CompletedErases: 4}})
	if sequence, present := state.LastSequence(); !present || sequence != 4 {
		t.Fatalf("last sequence=%d/%t", sequence, present)
	}
	owner, present, err := state.LookupOwner(2)
	if err != nil || !present || owner != (Owner{Logical: 2, Physical: 1, PublicationSequence: 4, CompletedErases: 4}) {
		t.Fatalf("lookup owner=%+v/%t/%v", owner, present, err)
	}
}

func TestExactDuplicatePreservesEntireState(t *testing.T) {
	state, _ := New(3, 6)
	first := publish(1, 1, 2, 7, 0)
	state, _, err := Apply(state, first)
	if err != nil {
		t.Fatal(err)
	}
	before := state
	ownersBefore := state.Owners()
	next, outcome, err := Apply(state, first)
	if err != nil || outcome != (ftlmappingreplaysequence.Outcome{Kind: ftlmappingreplaysequence.Duplicate}) || !sameState(next, before) {
		t.Fatalf("duplicate next/outcome/err=%+v/%+v/%v", next.Owners(), outcome, err)
	}
	if len(ownersBefore) != 1 || ownersBefore[0] != (Owner{Logical: 1, Physical: 2, PublicationSequence: 1, CompletedErases: 7}) {
		t.Fatalf("predecessor owners changed: %+v", ownersBefore)
	}
}

func TestPublishRejectsOccupiedPhysicalAfterPriorSequenceCheck(t *testing.T) {
	state, _ := New(3, 6)
	first := publish(1, 0, 2, 0, 0)
	state, _, err := Apply(state, first)
	if err != nil {
		t.Fatal(err)
	}
	before := state
	wrongPrior := publish(2, 1, 2, 0, 1)
	if next, outcome, gotErr := Apply(state, wrongPrior); gotErr != ErrHistoryConflict || outcome != (ftlmappingreplaysequence.Outcome{}) || !sameState(next, before) {
		t.Fatalf("prior sequence must precede target occupancy: outcome=%+v err=%v", outcome, gotErr)
	}
	occupied := publish(2, 1, 2, 0, 0)
	if next, outcome, gotErr := Apply(state, occupied); gotErr != ErrTargetOccupied || outcome != (ftlmappingreplaysequence.Outcome{}) || !sameState(next, before) {
		t.Fatalf("occupied target outcome=%+v err=%v", outcome, gotErr)
	}
}

func TestLoseRequiresExactPhysicalAndGeneration(t *testing.T) {
	state, _ := New(3, 6)
	state, _, _ = Apply(state, publish(1, 0, 2, 5, 0))
	wrongPhysical := loss(2, 0, 3, 5, 1)
	if next, outcome, err := Apply(state, wrongPhysical); err != ErrHistoryConflict || outcome != (ftlmappingreplaysequence.Outcome{}) || !sameState(next, state) {
		t.Fatalf("wrong loss physical outcome=%+v err=%v", outcome, err)
	}
	wrongGeneration := loss(2, 0, 2, 4, 1)
	if next, outcome, err := Apply(state, wrongGeneration); err != ErrHistoryConflict || outcome != (ftlmappingreplaysequence.Outcome{}) || !sameState(next, state) {
		t.Fatalf("wrong loss generation outcome=%+v err=%v", outcome, err)
	}
	correct := loss(2, 0, 2, 5, 1)
	next, outcome, err := Apply(state, correct)
	if err != nil || outcome.Kind != ftlmappingreplaysequence.Accepted || len(next.Owners()) != 0 {
		t.Fatalf("correct loss outcome=%+v err=%v owners=%+v", outcome, err, next.Owners())
	}
}

func TestSequenceCodecGeometryAndAddressPrecedence(t *testing.T) {
	if _, err := New(0, 2); err != ftlpagemap.ErrInvalidGeometry {
		t.Fatalf("zero geometry error=%v", err)
	}
	if _, err := New(64, 128); err != nil {
		t.Fatalf("maximum geometry: %v", err)
	}
	var zero State
	if _, _, err := Apply(zero, ftlmappingrecord.Record{Kind: 99}); err != ftlpagemap.ErrInvalidGeometry {
		t.Fatalf("state configuration precedes codec: %v", err)
	}
	state, _ := New(3, 6)
	if _, _, err := Apply(state, ftlmappingrecord.Record{Kind: 99, Sequence: 0}); err != ftlmappingrecord.ErrKind {
		t.Fatalf("codec refusal identity: %v", err)
	}
	if _, _, err := Apply(state, publish(2, 99, 99, 0, 0)); err != ftlmappingreplaysequence.ErrGap {
		t.Fatalf("sequence gap precedes addresses: %v", err)
	}
	state, _, err := Apply(state, publish(1, 0, 0, 0, 0))
	if err != nil {
		t.Fatal(err)
	}
	if _, _, err := Apply(state, publish(1, 99, 99, 0, 0)); err != ftlmappingreplaysequence.ErrConflict {
		t.Fatalf("same-sequence conflict precedes addresses: %v", err)
	}
	if _, _, err := Apply(state, publish(2, 99, 99, 0, 1)); err != ftlpagemap.ErrInvalidLogicalPage {
		t.Fatalf("logical bound precedes physical bound: %v", err)
	}
	if _, _, err := Apply(state, publish(2, 1, 99, 0, 0)); err != ftlpagemap.ErrInvalidPhysicalPage {
		t.Fatalf("physical bound error: %v", err)
	}
	if _, _, err := Apply(state, publish(2, 0, 1, 0, 0)); err != ErrHistoryConflict {
		t.Fatalf("prior owner sequence error: %v", err)
	}
}

func TestOwnerObservationsAreScalarAndDetachedSorted(t *testing.T) {
	state, _ := New(4, 8)
	for _, record := range []ftlmappingrecord.Record{
		publish(1, 3, 7, 1, 0),
		publish(2, 1, 5, 2, 0),
		publish(3, 2, 6, 3, 0),
	} {
		var err error
		state, _, err = Apply(state, record)
		if err != nil {
			t.Fatal(err)
		}
	}
	want := []Owner{
		{Logical: 1, Physical: 5, PublicationSequence: 2, CompletedErases: 2},
		{Logical: 2, Physical: 6, PublicationSequence: 3, CompletedErases: 3},
		{Logical: 3, Physical: 7, PublicationSequence: 1, CompletedErases: 1},
	}
	owners := state.Owners()
	if !equalOwners(owners, want) {
		t.Fatalf("owners=%+v want %+v", owners, want)
	}
	owners[0] = Owner{Logical: 0, Physical: 0}
	owners = append(owners, Owner{Logical: 0, Physical: 1})
	if !equalOwners(state.Owners(), want) {
		t.Fatalf("mutating owner snapshot changed state: %+v", state.Owners())
	}
	owner, present, err := state.LookupOwner(3)
	if err != nil || !present || owner != want[2] {
		t.Fatalf("scalar owner=%+v/%t/%v", owner, present, err)
	}
	owner.Physical = 0
	if after, found, err := state.LookupOwner(3); err != nil || !found || after != want[2] {
		t.Fatalf("mutating scalar owner changed state: %+v/%t/%v", after, found, err)
	}
	if _, present, err := state.LookupOwner(0); err != nil || present {
		t.Fatalf("unowned query present=%t err=%v", present, err)
	}
	if _, _, err := state.LookupOwner(-1); err != ftlpagemap.ErrInvalidLogicalPage {
		t.Fatalf("negative owner query error=%v", err)
	}
	if _, _, err := state.LookupOwner(4); err != ftlpagemap.ErrInvalidLogicalPage {
		t.Fatalf("out-of-range owner query error=%v", err)
	}
}

func TestHistoricalGenerationIsNotRecheckedAgainstTerminalMedia(t *testing.T) {
	state, _ := New(1, 3)
	old := publish(1, 0, 0, 0, 0)
	state, _, err := Apply(state, old)
	if err != nil {
		t.Fatal(err)
	}
	// The historical physical page may be reclaimed and have a newer terminal
	// generation; replay still applies the later durable replacement record.
	replacement := publish(2, 0, 1, 1, 1)
	state, outcome, err := Apply(state, replacement)
	if err != nil || outcome.Kind != ftlmappingreplaysequence.Accepted {
		t.Fatalf("replacement after historical reclaim: %+v/%v", outcome, err)
	}
	assertOwners(t, state, []Owner{{Logical: 0, Physical: 1, PublicationSequence: 2, CompletedErases: 1}})
}

func TestExhaustiveBoundedOwnerHistories(t *testing.T) {
	alphabet := replayAlphabet()
	transitions := 0
	for length := 0; length <= 4; length++ {
		histories := 1
		for range length {
			histories *= len(alphabet)
		}
		for encoded := 0; encoded < histories; encoded++ {
			commands := encoded
			actual, err := New(3, 6)
			if err != nil {
				t.Fatal(err)
			}
			model := newModel(3, 6)
			for step := 0; step < length; step++ {
				record := alphabet[commands%len(alphabet)]
				commands /= len(alphabet)
				before := actual
				wantState, wantOutcome, wantErr := modelApply(model, record)
				next, outcome, gotErr := Apply(actual, record)
				if gotErr != wantErr || outcome != wantOutcome {
					t.Fatalf("history len=%d id=%d step=%d record=%+v got=%+v/%v want=%+v/%v", length, encoded, step, record, outcome, gotErr, wantOutcome, wantErr)
				}
				if gotErr != nil {
					if !sameState(next, before) || !sameModel(model, wantState) {
						t.Fatalf("refusal mutated current history len=%d id=%d step=%d", length, encoded, step)
					}
				} else {
					actual, model = next, wantState
				}
				compareModel(t, actual, model)
				transitions++
			}
		}
	}
	if transitions != 43210 {
		t.Fatalf("bounded history transitions=%d, want 43210", transitions)
	}
}

func TestSeededOwnerHistories(t *testing.T) {
	random := rand.New(rand.NewSource(0xDB05E3B1))
	alphabet := replayAlphabet()
	steps, accepted, duplicate, refused := 0, 0, 0, 0
	for history := 0; history < 256; history++ {
		actual, _ := New(3, 6)
		model := newModel(3, 6)
		for step := 0; step < 24; step++ {
			record := alphabet[random.Intn(len(alphabet))]
			before := actual
			wantState, wantOutcome, wantErr := modelApply(model, record)
			next, outcome, gotErr := Apply(actual, record)
			if gotErr != wantErr || outcome != wantOutcome {
				t.Fatalf("seed history=%d step=%d got=%+v/%v want=%+v/%v", history, step, outcome, gotErr, wantOutcome, wantErr)
			}
			if gotErr == nil {
				actual, model = next, wantState
				switch outcome.Kind {
				case ftlmappingreplaysequence.Accepted:
					accepted++
				case ftlmappingreplaysequence.Duplicate:
					duplicate++
				default:
					t.Fatalf("unknown outcome %d", outcome.Kind)
				}
			} else {
				refused++
				if !sameState(next, before) {
					t.Fatalf("seed refusal mutated state history=%d step=%d", history, step)
				}
			}
			compareModel(t, actual, model)
			steps++
		}
	}
	if steps != 6144 || accepted == 0 || duplicate == 0 || refused == 0 {
		t.Fatalf("seed counts steps=%d accepted=%d duplicate=%d refused=%d", steps, accepted, duplicate, refused)
	}
	t.Logf("seed 0xDB05E3B1: %d steps, %d accepted, %d duplicates, %d refusals", steps, accepted, duplicate, refused)
}

func FuzzReplayOwnerHistories(f *testing.F) {
	for _, commands := range [][]byte{{0, 1, 3, 4, 6}, {0, 3, 5, 7, 2, 9}, {0, 8, 0, 1, 4, 2}} {
		f.Add(commands)
	}
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 256 {
			return
		}
		alphabet := replayAlphabet()
		actual, err := New(3, 6)
		if err != nil {
			t.Fatal(err)
		}
		model := newModel(3, 6)
		for index, command := range commands {
			record := alphabet[int(command)%len(alphabet)]
			before := actual
			wantState, wantOutcome, wantErr := modelApply(model, record)
			next, outcome, gotErr := Apply(actual, record)
			if gotErr != wantErr || outcome != wantOutcome {
				t.Fatalf("command %d record=%+v got=%+v/%v want=%+v/%v", index, record, outcome, gotErr, wantOutcome, wantErr)
			}
			if gotErr == nil {
				actual, model = next, wantState
			} else if !sameState(next, before) {
				t.Fatalf("refusal mutated state at command %d", index)
			}
			compareModel(t, actual, model)
		}
	})
}

type modelState struct {
	logicalCount  int64
	physicalCount int64
	last          ftlmappingrecord.Record
	hasLast       bool
	owners        map[int64]Owner
}

func newModel(logical, physical int64) modelState {
	return modelState{logicalCount: logical, physicalCount: physical, owners: make(map[int64]Owner)}
}

func modelApply(before modelState, record ftlmappingrecord.Record) (modelState, ftlmappingreplaysequence.Outcome, error) {
	if _, err := ftlmappingrecord.Encode(record); err != nil {
		return before, ftlmappingreplaysequence.Outcome{}, err
	}
	if !before.hasLast {
		if record.Sequence != 1 {
			return before, ftlmappingreplaysequence.Outcome{}, ftlmappingreplaysequence.ErrGap
		}
	} else if record.Sequence == before.last.Sequence {
		if record == before.last {
			return before, ftlmappingreplaysequence.Outcome{Kind: ftlmappingreplaysequence.Duplicate}, nil
		}
		return before, ftlmappingreplaysequence.Outcome{}, ftlmappingreplaysequence.ErrConflict
	} else if record.Sequence < before.last.Sequence {
		return before, ftlmappingreplaysequence.Outcome{}, ftlmappingreplaysequence.ErrOlder
	} else if before.last.Sequence == ^uint64(0) || record.Sequence-before.last.Sequence != 1 {
		return before, ftlmappingreplaysequence.Outcome{}, ftlmappingreplaysequence.ErrGap
	}
	if record.Logical < 0 || record.Logical >= before.logicalCount {
		return before, ftlmappingreplaysequence.Outcome{}, ftlpagemap.ErrInvalidLogicalPage
	}
	if record.Physical < 0 || record.Physical >= before.physicalCount {
		return before, ftlmappingreplaysequence.Outcome{}, ftlpagemap.ErrInvalidPhysicalPage
	}
	current, present := before.owners[record.Logical]
	prior := uint64(0)
	if present {
		prior = current.PublicationSequence
	}
	if record.PriorPublication != prior {
		return before, ftlmappingreplaysequence.Outcome{}, ErrHistoryConflict
	}
	next := cloneModel(before)
	switch record.Kind {
	case ftlmappingrecord.Publish:
		for _, owner := range before.owners {
			if owner.Physical == record.Physical {
				return before, ftlmappingreplaysequence.Outcome{}, ErrTargetOccupied
			}
		}
		next.owners[record.Logical] = Owner{
			Logical: record.Logical, Physical: record.Physical,
			PublicationSequence: record.Sequence, CompletedErases: record.CompletedErases,
		}
	case ftlmappingrecord.Lose:
		if !present || record.Physical != current.Physical || record.CompletedErases != current.CompletedErases {
			return before, ftlmappingreplaysequence.Outcome{}, ErrHistoryConflict
		}
		delete(next.owners, record.Logical)
	}
	next.last = record
	next.hasLast = true
	return next, ftlmappingreplaysequence.Outcome{Kind: ftlmappingreplaysequence.Accepted}, nil
}

func cloneModel(model modelState) modelState {
	clone := model
	clone.owners = make(map[int64]Owner, len(model.owners))
	for logical, owner := range model.owners {
		clone.owners[logical] = owner
	}
	return clone
}

func sameModel(left, right modelState) bool {
	if left.logicalCount != right.logicalCount || left.physicalCount != right.physicalCount || left.last != right.last || left.hasLast != right.hasLast || len(left.owners) != len(right.owners) {
		return false
	}
	for logical, owner := range left.owners {
		if right.owners[logical] != owner {
			return false
		}
	}
	return true
}

func compareModel(t *testing.T, actual State, model modelState) {
	t.Helper()
	if actual.logicalCount != model.logicalCount || actual.physicalCount != model.physicalCount {
		t.Fatalf("geometry=(%d,%d) want (%d,%d)", actual.logicalCount, actual.physicalCount, model.logicalCount, model.physicalCount)
	}
	sequence, present := actual.LastSequence()
	if present != model.hasLast || present && sequence != model.last.Sequence {
		t.Fatalf("last sequence=%d/%t want=%d/%t", sequence, present, model.last.Sequence, model.hasLast)
	}
	want := make([]Owner, 0, len(model.owners))
	for _, owner := range model.owners {
		want = append(want, owner)
	}
	sort.Slice(want, func(i, j int) bool { return want[i].Logical < want[j].Logical })
	if !equalOwners(actual.Owners(), want) {
		t.Fatalf("owners=%+v want %+v", actual.Owners(), want)
	}
}

func sameState(left, right State) bool {
	leftSequence, leftPresent := left.LastSequence()
	rightSequence, rightPresent := right.LastSequence()
	return left.logicalCount == right.logicalCount && left.physicalCount == right.physicalCount &&
		leftPresent == rightPresent && (!leftPresent || leftSequence == rightSequence) && equalOwners(left.Owners(), right.Owners())
}

func equalOwners(left, right []Owner) bool {
	if len(left) != len(right) {
		return false
	}
	for index := range left {
		if left[index] != right[index] {
			return false
		}
	}
	return true
}

func assertOwners(t *testing.T, state State, want []Owner) {
	t.Helper()
	if !equalOwners(state.Owners(), want) {
		t.Fatalf("owners=%+v want %+v", state.Owners(), want)
	}
}

func replayAlphabet() []ftlmappingrecord.Record {
	return []ftlmappingrecord.Record{
		publish(1, 0, 2, 0, 0),
		publish(1, 0, 2, 0, 0),
		publish(1, 0, 3, 0, 0),
		publish(2, 0, 3, 1, 1),
		loss(2, 0, 2, 0, 1),
		loss(3, 0, 3, 1, 2),
		publish(4, 2, 4, 0, 0),
		publish(2, 8, 8, 0, 1),
		publish(2, 1, 8, 0, 0),
		{Kind: 99, Sequence: 2},
	}
}

func publish(sequence uint64, logical, physical int64, generation uint64, prior uint64) ftlmappingrecord.Record {
	return ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: sequence, Logical: logical, Physical: physical, CompletedErases: generation, PriorPublication: prior}
}

func loss(sequence uint64, logical, physical int64, generation uint64, prior uint64) ftlmappingrecord.Record {
	return ftlmappingrecord.Record{Kind: ftlmappingrecord.Lose, Sequence: sequence, Logical: logical, Physical: physical, CompletedErases: generation, PriorPublication: prior}
}
