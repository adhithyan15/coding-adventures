package ftlprotectederaseintent_test

import (
	"math/rand"
	"reflect"
	"testing"

	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	ftlprotectederaseintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func validFixture(pages int) (ftleraseroleevidence.Geometry, uint64, ftlmetadatarecordreader.Observation, ftleraseroleevidence.BlockObservation) {
	geometry := ftleraseroleevidence.Geometry{BlockCount: 3, PagesPerBlock: int64(pages), MaxCompletedErases: 8}
	sequence := uint64(23)
	stale := make([]bool, pages)
	markers := make([]bool, pages)
	stale[pages-1] = true
	markers[pages-1] = true
	return geometry, sequence,
		ftlmetadatarecordreader.Observation{
			Block: 8, Page: 4, CompletedErases: 51,
			Slot: ftlmetadatarecordslot.Observation{
				State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent,
				EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: sequence, Block: 1, CompletedErases: 2, Stale: stale},
			},
		},
		ftleraseroleevidence.BlockObservation{Block: 1, CompletedErases: 2, IncompleteErase: true, Programmed: markers}
}

func TestBindUsesExpectedSequence(t *testing.T) {
	geometry, sequence, record, target := validFixture(4)
	got, err := ftlprotectederaseintent.Bind(geometry, sequence, record, target)
	if err != nil {
		t.Fatal(err)
	}
	if got.Sequence != sequence {
		t.Fatalf("sequence should come from caller selection: got %d want %d", got.Sequence, sequence)
	}
	if got.MetadataBlock != 8 || got.MetadataPage != 4 || got.TargetBlock != 1 || got.TargetCompletedErases != 2 {
		t.Fatalf("binding lost metadata or target coordinates: %+v", got)
	}
	if !reflect.DeepEqual(got.Roles, []ftlpagemap.PhysicalStatus{ftlpagemap.Free, ftlpagemap.Free, ftlpagemap.Free, ftlpagemap.Stale}) {
		t.Fatalf("roles=%v", got.Roles)
	}
}

func TestBindKeepsMetadataGenerationSeparate(t *testing.T) {
	geometry, sequence, record, target := validFixture(4)
	got, err := ftlprotectederaseintent.Bind(geometry, sequence, record, target)
	if err != nil {
		t.Fatal(err)
	}
	if got.MetadataCompletedErases != 51 || got.TargetCompletedErases != 2 {
		t.Fatalf("metadata provenance generation was substituted: metadata=%d target=%d", got.MetadataCompletedErases, got.TargetCompletedErases)
	}
	want := []ftlpagemap.PhysicalStatus{ftlpagemap.Free, ftlpagemap.Free, ftlpagemap.Free, ftlpagemap.Stale}
	if !reflect.DeepEqual(got.Roles, want) {
		t.Fatalf("roles=%v; want %v", got.Roles, want)
	}
}

func TestBindShapePrecedesTargetQualification(t *testing.T) {
	_, sequence, record, target := validFixture(3)
	tests := []struct {
		name string
		edit func(*ftlmetadatarecordreader.Observation)
	}{
		{"uncommitted", func(r *ftlmetadatarecordreader.Observation) { r.Slot.State = ftlmappingrecordpage.Spent }},
		{"mapping family", func(r *ftlmetadatarecordreader.Observation) { r.Slot.Family = ftlmetadatarecordslot.Mapping }},
		{"nonzero mapping", func(r *ftlmetadatarecordreader.Observation) { r.Slot.Mapping = ftlmappingrecord.Record{Sequence: 1} }},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			bad := record
			test.edit(&bad)
			invalidGeometry := ftleraseroleevidence.Geometry{}
			got, err := ftlprotectederaseintent.Bind(invalidGeometry, sequence, bad, target)
			if err != ftlprotectederaseintent.ErrIntentRequired || !zeroBinding(got) {
				t.Fatalf("Bind() = %+v, %v; want zero binding and shape refusal", got, err)
			}
		})
	}
}

func TestBindForwardsQualifierErrorsAndZeroValue(t *testing.T) {
	geometry, sequence, record, target := validFixture(3)
	tests := []struct {
		name string
		edit func(*ftleraseroleevidence.Geometry, *uint64, *ftlmetadatarecordreader.Observation, *ftleraseroleevidence.BlockObservation)
		want error
	}{
		{"invalid geometry", func(g *ftleraseroleevidence.Geometry, _ *uint64, _ *ftlmetadatarecordreader.Observation, _ *ftleraseroleevidence.BlockObservation) {
			*g = ftleraseroleevidence.Geometry{}
		}, ftleraseroleevidence.ErrInvalidGeometry},
		{"intent sequence", func(_ *ftleraseroleevidence.Geometry, seq *uint64, _ *ftlmetadatarecordreader.Observation, _ *ftleraseroleevidence.BlockObservation) {
			*seq++
		}, ftleraseroleevidence.ErrIntentSequenceMismatch},
		{"block ordinal", func(_ *ftleraseroleevidence.Geometry, _ *uint64, _ *ftlmetadatarecordreader.Observation, v *ftleraseroleevidence.BlockObservation) {
			v.Block = 9
		}, ftleraseroleevidence.ErrInvalidBlock},
		{"completed block", func(_ *ftleraseroleevidence.Geometry, _ *uint64, _ *ftlmetadatarecordreader.Observation, v *ftleraseroleevidence.BlockObservation) {
			v.IncompleteErase = false
		}, ftleraseroleevidence.ErrBlockNotIncomplete},
		{"budget exhausted", func(_ *ftleraseroleevidence.Geometry, _ *uint64, _ *ftlmetadatarecordreader.Observation, v *ftleraseroleevidence.BlockObservation) {
			v.CompletedErases = 8
		}, ftleraseroleevidence.ErrEraseBudgetExhausted},
		{"evidence shape", func(_ *ftleraseroleevidence.Geometry, _ *uint64, r *ftlmetadatarecordreader.Observation, _ *ftleraseroleevidence.BlockObservation) {
			r.Slot.EraseIntent.Stale = []bool{true}
		}, ftleraseroleevidence.ErrInvalidEvidenceShape},
		{"intent block", func(_ *ftleraseroleevidence.Geometry, _ *uint64, r *ftlmetadatarecordreader.Observation, _ *ftleraseroleevidence.BlockObservation) {
			r.Slot.EraseIntent.Block++
		}, ftleraseroleevidence.ErrIntentBlockMismatch},
		{"intent generation", func(_ *ftleraseroleevidence.Geometry, _ *uint64, r *ftlmetadatarecordreader.Observation, _ *ftleraseroleevidence.BlockObservation) {
			r.Slot.EraseIntent.CompletedErases++
		}, ftleraseroleevidence.ErrIntentGenerationMismatch},
		{"no stale role", func(_ *ftleraseroleevidence.Geometry, _ *uint64, r *ftlmetadatarecordreader.Observation, _ *ftleraseroleevidence.BlockObservation) {
			r.Slot.EraseIntent.Stale = []bool{false, false, false}
		}, ftleraseroleevidence.ErrNoStalePages},
		{"programmed free role", func(_ *ftleraseroleevidence.Geometry, _ *uint64, _ *ftlmetadatarecordreader.Observation, v *ftleraseroleevidence.BlockObservation) {
			v.Programmed[0] = true
		}, ftleraseroleevidence.ErrProgrammedFreePage},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			g, seq, r := geometry, sequence, record
			observed := target
			test.edit(&g, &seq, &r, &observed)
			got, err := ftlprotectederaseintent.Bind(g, seq, r, observed)
			if err != test.want || !zeroBinding(got) {
				t.Fatalf("Bind() = %+v, %v; want zero binding and %v", got, err, test.want)
			}
		})
	}
}

func TestBindOwnsRolesInBothDirections(t *testing.T) {
	geometry, sequence, record, target := validFixture(4)
	inputStale := record.Slot.EraseIntent.Stale
	inputMarkers := target.Programmed
	got, err := ftlprotectederaseintent.Bind(geometry, sequence, record, target)
	if err != nil {
		t.Fatal(err)
	}
	inputStale[3] = false
	inputMarkers[0] = true
	if got.Roles[3] != ftlpagemap.Stale || got.Roles[0] != ftlpagemap.Free {
		t.Fatalf("input mutation changed roles: %v", got.Roles)
	}
	got.Roles[3] = ftlpagemap.Free
	if inputStale[3] || got.Roles[3] != ftlpagemap.Free {
		t.Fatal("result mutation unexpectedly changed caller's intent or was not retained locally")
	}
	record.Slot.EraseIntent.Stale[3] = true
	target.Programmed[0] = false
	second, err := ftlprotectederaseintent.Bind(geometry, sequence, record, target)
	if err != nil || second.Roles[3] != ftlpagemap.Stale {
		t.Fatalf("later bind inherited earlier result mutation: %v, %v", second.Roles, err)
	}
}

func TestBindMatchesIndependentRoleModelExhaustively(t *testing.T) {
	checked, accepted, refused := 0, 0, 0
	for pages := 2; pages <= 6; pages++ {
		geometry, sequence, record, target := validFixture(pages)
		for staleMask := 0; staleMask < 1<<pages; staleMask++ {
			for markerMask := 0; markerMask < 1<<pages; markerMask++ {
				r := record
				r.Slot.EraseIntent.Stale = make([]bool, pages)
				o := target
				o.Programmed = make([]bool, pages)
				for page := 0; page < pages; page++ {
					r.Slot.EraseIntent.Stale[page] = staleMask&(1<<page) != 0
					o.Programmed[page] = markerMask&(1<<page) != 0
				}
				want, wantErr := modelBind(geometry, sequence, r, o)
				got, err := ftlprotectederaseintent.Bind(geometry, sequence, r, o)
				if !sameError(err, wantErr) || !sameBinding(got, want) {
					t.Fatalf("pages=%d stale=%b markers=%b got=%+v/%v want=%+v/%v", pages, staleMask, markerMask, got, err, want, wantErr)
				}
				checked++
				if err == nil {
					accepted++
				} else {
					refused++
				}
			}
		}
	}
	if checked != 5456 || accepted == 0 || refused == 0 {
		t.Fatalf("checked=%d accepted=%d refused=%d", checked, accepted, refused)
	}
	t.Logf("independent oracle checked %d marker/stale pairs (%d accepted, %d refused)", checked, accepted, refused)
}

func TestBindSeededMetadataAndTargetHistories(t *testing.T) {
	rng := rand.New(rand.NewSource(0xe3b3a2))
	accepted, refused := 0, 0
	for trial := 0; trial < 6000; trial++ {
		pages := 2 + rng.Intn(7)
		geometry, sequence, record, target := validFixture(pages)
		switch rng.Intn(7) {
		case 0:
			sequence++
		case 1:
			target.Block = int64(rng.Intn(5) - 1)
		case 2:
			target.IncompleteErase = false
		case 3:
			target.CompletedErases = geometry.MaxCompletedErases
		case 4:
			record.Slot.EraseIntent.CompletedErases++
		case 5:
			record.CompletedErases = rng.Uint64()
		case 6:
			target.Programmed[rng.Intn(pages)] = true
		}
		want, wantErr := modelBind(geometry, sequence, record, target)
		got, err := ftlprotectederaseintent.Bind(geometry, sequence, record, target)
		if !sameError(err, wantErr) || !sameBinding(got, want) {
			t.Fatalf("trial=%d got=%+v/%v want=%+v/%v", trial, got, err, want, wantErr)
		}
		if err == nil {
			accepted++
		} else {
			refused++
		}
	}
	if accepted == 0 || refused == 0 {
		t.Fatalf("accepted=%d refused=%d", accepted, refused)
	}
	t.Logf("seeded model checked 6,000 binds (%d accepted, %d refused)", accepted, refused)
}

func FuzzBindBoundedEvidence(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 0, 1}, {0xff, 0x55, 0xaa, 0x03, 0x81}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 64 {
			raw = raw[:64]
		}
		rng := rand.New(rand.NewSource(seedFor(raw)))
		pages := 2 + rng.Intn(7)
		geometry, sequence, record, target := validFixture(pages)
		for i := 0; i < pages; i++ {
			record.Slot.EraseIntent.Stale[i] = rng.Intn(2) == 1
			target.Programmed[i] = rng.Intn(2) == 1
		}
		if len(raw) > 0 {
			switch raw[0] % 6 {
			case 0:
				sequence++
			case 1:
				target.Block = int64(raw[0])
			case 2:
				target.IncompleteErase = false
			case 3:
				target.CompletedErases = geometry.MaxCompletedErases
			case 4:
				record.Slot.State = ftlmappingrecordpage.Spent
			case 5:
				record.CompletedErases = uint64(raw[0])
			}
		}
		want, wantErr := modelBind(geometry, sequence, record, target)
		got, err := ftlprotectederaseintent.Bind(geometry, sequence, record, target)
		if !sameError(err, wantErr) || !sameBinding(got, want) {
			t.Fatalf("raw=%x got=%+v/%v want=%+v/%v", raw, got, err, want, wantErr)
		}
	})
}

func modelBind(g ftleraseroleevidence.Geometry, seq uint64, record ftlmetadatarecordreader.Observation, target ftleraseroleevidence.BlockObservation) (ftlprotectederaseintent.Binding, error) {
	if record.Slot.State != ftlmappingrecordpage.Committed || record.Slot.Family != ftlmetadatarecordslot.EraseIntent || record.Slot.Mapping != (ftlmappingrecord.Record{}) {
		return ftlprotectederaseintent.Binding{}, ftlprotectederaseintent.ErrIntentRequired
	}
	// This oracle deliberately computes the documented proof independently of Qualify.
	if g.BlockCount < 1 || g.PagesPerBlock < 1 || g.BlockCount > 128 || g.PagesPerBlock > 128 || g.BlockCount > 128/g.PagesPerBlock || g.BlockCount*g.PagesPerBlock < 2 {
		return ftlprotectederaseintent.Binding{}, ftleraseroleevidence.ErrInvalidGeometry
	}
	if g.MaxCompletedErases > 9007199254740991 {
		return ftlprotectederaseintent.Binding{}, ftleraseroleevidence.ErrInvalidEraseCount
	}
	if target.Block < 0 || target.Block >= g.BlockCount {
		return ftlprotectederaseintent.Binding{}, ftleraseroleevidence.ErrInvalidBlock
	}
	if !target.IncompleteErase {
		return ftlprotectederaseintent.Binding{}, ftleraseroleevidence.ErrBlockNotIncomplete
	}
	if target.CompletedErases > g.MaxCompletedErases {
		return ftlprotectederaseintent.Binding{}, ftleraseroleevidence.ErrInvalidEraseCount
	}
	if target.CompletedErases == g.MaxCompletedErases {
		return ftlprotectederaseintent.Binding{}, ftleraseroleevidence.ErrEraseBudgetExhausted
	}
	if int64(len(record.Slot.EraseIntent.Stale)) != g.PagesPerBlock || int64(len(target.Programmed)) != g.PagesPerBlock {
		return ftlprotectederaseintent.Binding{}, ftleraseroleevidence.ErrInvalidEvidenceShape
	}
	intent := record.Slot.EraseIntent
	if seq == 0 || intent.Sequence != seq {
		return ftlprotectederaseintent.Binding{}, ftleraseroleevidence.ErrIntentSequenceMismatch
	}
	if intent.Block != target.Block {
		return ftlprotectederaseintent.Binding{}, ftleraseroleevidence.ErrIntentBlockMismatch
	}
	if intent.CompletedErases != target.CompletedErases {
		return ftlprotectederaseintent.Binding{}, ftleraseroleevidence.ErrIntentGenerationMismatch
	}
	hasStale := false
	for _, stale := range intent.Stale {
		hasStale = hasStale || stale
	}
	if !hasStale {
		return ftlprotectederaseintent.Binding{}, ftleraseroleevidence.ErrNoStalePages
	}
	roles := make([]ftlpagemap.PhysicalStatus, len(intent.Stale))
	for i, stale := range intent.Stale {
		if target.Programmed[i] && !stale {
			return ftlprotectederaseintent.Binding{}, ftleraseroleevidence.ErrProgrammedFreePage
		}
		if stale {
			roles[i] = ftlpagemap.Stale
		} else {
			roles[i] = ftlpagemap.Free
		}
	}
	return ftlprotectederaseintent.Binding{MetadataBlock: record.Block, MetadataPage: record.Page, MetadataCompletedErases: record.CompletedErases,
		TargetBlock: target.Block, TargetCompletedErases: target.CompletedErases, Sequence: seq, Roles: roles}, nil
}

func sameBinding(a, b ftlprotectederaseintent.Binding) bool {
	return a.MetadataBlock == b.MetadataBlock && a.MetadataPage == b.MetadataPage && a.MetadataCompletedErases == b.MetadataCompletedErases &&
		a.TargetBlock == b.TargetBlock && a.TargetCompletedErases == b.TargetCompletedErases && a.Sequence == b.Sequence && reflect.DeepEqual(a.Roles, b.Roles)
}

func zeroBinding(value ftlprotectederaseintent.Binding) bool {
	return value.MetadataBlock == 0 && value.MetadataPage == 0 && value.MetadataCompletedErases == 0 &&
		value.TargetBlock == 0 && value.TargetCompletedErases == 0 && value.Sequence == 0 && value.Roles == nil
}

func sameError(a, b error) bool { return a == b }

func seedFor(raw []byte) int64 {
	var h uint64 = 1469598103934665603
	for _, b := range raw {
		h = (h ^ uint64(b)) * 1099511628211
	}
	return int64(h)
}

func TestCheckCapturedIntentMatchesAndPinsComparisonOrder(t *testing.T) {
	_, _, record, _ := validFixture(4)
	capture := record.Slot.EraseIntent
	if err := ftlprotectederaseintent.CheckCapturedIntent(record, capture); err != nil {
		t.Fatalf("exact capture refused: %v", err)
	}
	shape := record
	shape.Slot.State = ftlmappingrecordpage.Spent
	sequence := capture
	sequence.Sequence++
	target := capture
	target.Block++
	generation := capture
	generation.CompletedErases++
	length := capture
	length.Stale = []bool{true}
	stale := capture
	stale.Stale = []bool{true, true, true, true}
	cases := []struct {
		name    string
		record  ftlmetadatarecordreader.Observation
		capture ftleraseroleevidence.RetainedIntent
		want    error
	}{
		{"selected record shape", shape, capture, ftlprotectederaseintent.ErrIntentRequired},
		{"sequence before all other fields", record, func() ftleraseroleevidence.RetainedIntent {
			v := sequence
			v.Block++
			v.CompletedErases++
			v.Stale = []bool{true}
			return v
		}(), ftleraseroleevidence.ErrIntentSequenceMismatch},
		{"target block before generation and shape", record, func() ftleraseroleevidence.RetainedIntent {
			v := target
			v.CompletedErases++
			v.Stale = []bool{true}
			return v
		}(), ftleraseroleevidence.ErrIntentBlockMismatch},
		{"target generation before shape", record, func() ftleraseroleevidence.RetainedIntent { v := generation; v.Stale = []bool{true}; return v }(), ftleraseroleevidence.ErrIntentGenerationMismatch},
		{"mask length", record, length, ftleraseroleevidence.ErrInvalidEvidenceShape},
		{"stale bit", record, stale, ftlprotectederaseintent.ErrStaleMaskMismatch},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			if got := ftlprotectederaseintent.CheckCapturedIntent(tc.record, tc.capture); got != tc.want {
				t.Fatalf("CheckCapturedIntent()=%v want exact %v", got, tc.want)
			}
		})
	}
}

func TestCheckCapturedIntentRejectsTargetGenerationDrift(t *testing.T) {
	_, _, record, _ := validFixture(3)
	capture := record.Slot.EraseIntent
	capture.CompletedErases++
	if got := ftlprotectederaseintent.CheckCapturedIntent(record, capture); got != ftleraseroleevidence.ErrIntentGenerationMismatch {
		t.Fatalf("target generation mismatch not detected: got %v", got)
	}
}

func TestCheckCapturedIntentRejectsStaleRoleDrift(t *testing.T) {
	_, _, record, _ := validFixture(3)
	capture := record.Slot.EraseIntent
	capture.Stale = []bool{true, false, false}
	if got := ftlprotectederaseintent.CheckCapturedIntent(record, capture); got != ftlprotectederaseintent.ErrStaleMaskMismatch {
		t.Fatalf("stale role mismatch not detected: got %v", got)
	}
}

func TestCheckCapturedIntentDetectsInstalledProgramRoleDrift(t *testing.T) {
	intent := ftleraseroleevidence.RetainedIntent{Sequence: 31, Block: 1, CompletedErases: 2, Stale: []bool{true, false}}
	slot, err := ftlmetadatarecordslot.EncodeEraseIntentSlot(intent)
	if err != nil {
		t.Fatal(err)
	}
	installed, err := ftlmetadatarecordslot.Inspect(nandpageprogramcuts.PageState{Bytes: slot[:], Programmed: true})
	if err != nil || installed.State != ftlmappingrecordpage.Committed || installed.Family != ftlmetadatarecordslot.EraseIntent {
		t.Fatalf("installed frame=%+v/%v", installed, err)
	}
	record := ftlmetadatarecordreader.Observation{Block: 8, Page: 4, CompletedErases: 51, Slot: installed}
	captured := ftleraseroleevidence.RetainedIntent{Sequence: 31, Block: 1, CompletedErases: 2, Stale: []bool{true, false}}
	if err := ftlprotectederaseintent.CheckCapturedIntent(record, captured); err != nil {
		t.Fatalf("matching captured pre-erase roles refused: %v", err)
	}
	// A program after capture changes the second page's role without changing
	// either the target's erase generation or the durable intent identity.
	drifted := captured
	drifted.Stale = []bool{true, true}
	if err := ftlprotectederaseintent.CheckCapturedIntent(record, drifted); err != ftlprotectederaseintent.ErrStaleMaskMismatch {
		t.Fatalf("installed true stale-role drift result=%v", err)
	}
}

func TestCheckCapturedIntentDoesNotMutateEitherInput(t *testing.T) {
	_, _, record, _ := validFixture(5)
	capture := record.Slot.EraseIntent
	beforeRecord := append([]bool(nil), record.Slot.EraseIntent.Stale...)
	beforeCapture := append([]bool(nil), capture.Stale...)
	if err := ftlprotectederaseintent.CheckCapturedIntent(record, capture); err != nil {
		t.Fatal(err)
	}
	if !reflect.DeepEqual(record.Slot.EraseIntent.Stale, beforeRecord) || !reflect.DeepEqual(capture.Stale, beforeCapture) {
		t.Fatal("CheckCapturedIntent mutated caller-owned masks")
	}
}

func TestCheckCapturedIntentMatchesIndependentMasksExhaustively(t *testing.T) {
	checked, matched, refused := 0, 0, 0
	for pages := 1; pages <= 7; pages++ {
		_, _, record, _ := validFixture(pages)
		for recordMask := 1; recordMask < 1<<pages; recordMask++ {
			r := record
			r.Slot.EraseIntent.Stale = maskValues(pages, recordMask)
			for captureMask := 0; captureMask < 1<<pages; captureMask++ {
				capture := r.Slot.EraseIntent
				capture.Stale = maskValues(pages, captureMask)
				want := modelCheckCapturedIntent(r, capture)
				got := ftlprotectederaseintent.CheckCapturedIntent(r, capture)
				if got != want {
					t.Fatalf("pages=%d record=%b capture=%b got=%v want=%v", pages, recordMask, captureMask, got, want)
				}
				checked++
				if got == nil {
					matched++
				} else {
					refused++
				}
			}
		}
	}
	if checked != 21_590 || matched == 0 || refused == 0 {
		t.Fatalf("checked=%d matched=%d refused=%d", checked, matched, refused)
	}
	t.Logf("independent comparison checked %d mask pairs (%d match, %d refuse)", checked, matched, refused)
}

func TestCheckCapturedIntentSeededHistories(t *testing.T) {
	rng := rand.New(rand.NewSource(0xe3b3c3))
	matched, refused := 0, 0
	for trial := 0; trial < 5000; trial++ {
		pages := 1 + rng.Intn(8)
		_, _, record, _ := validFixture(pages)
		record.Slot.EraseIntent.Stale = randomNonzeroMask(rng, pages)
		capture := record.Slot.EraseIntent
		capture.Stale = randomMask(rng, pages)
		switch rng.Intn(7) {
		case 0:
			capture.Sequence++
		case 1:
			capture.Block++
		case 2:
			capture.CompletedErases++
		case 3:
			capture.Stale = randomMask(rng, pages+1)
		case 4:
			record.Slot.State = ftlmappingrecordpage.Spent
		case 5:
			capture = record.Slot.EraseIntent
		case 6:
			record.Slot.EraseIntent.Sequence++
		}
		want := modelCheckCapturedIntent(record, capture)
		got := ftlprotectederaseintent.CheckCapturedIntent(record, capture)
		if got != want {
			t.Fatalf("trial=%d got=%v want=%v record=%+v capture=%+v", trial, got, want, record.Slot.EraseIntent, capture)
		}
		if got == nil {
			matched++
		} else {
			refused++
		}
	}
	if matched == 0 || refused == 0 {
		t.Fatalf("matched=%d refused=%d", matched, refused)
	}
}

func FuzzCheckCapturedIntent(f *testing.F) {
	for _, seed := range [][]byte{{}, {1}, {0, 1, 2}, {0xff, 0x55, 0x03, 0x81}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 64 {
			raw = raw[:64]
		}
		rng := rand.New(rand.NewSource(seedFor(raw)))
		pages := 1 + rng.Intn(8)
		_, _, record, _ := validFixture(pages)
		record.Slot.EraseIntent.Stale = randomNonzeroMask(rng, pages)
		capture := record.Slot.EraseIntent
		capture.Stale = randomMask(rng, pages)
		if len(raw) > 0 {
			switch raw[0] % 6 {
			case 0:
				capture.Sequence++
			case 1:
				capture.Block++
			case 2:
				capture.CompletedErases++
			case 3:
				capture.Stale = randomMask(rng, pages+1)
			case 4:
				record.Slot.State = ftlmappingrecordpage.Spent
			case 5:
				record.Slot.EraseIntent.CompletedErases = 9_007_199_254_740_992
			}
		}
		want := modelCheckCapturedIntent(record, capture)
		got := ftlprotectederaseintent.CheckCapturedIntent(record, capture)
		if got != want {
			t.Fatalf("raw=%x got=%v want=%v", raw, got, want)
		}
	})
}

func modelCheckCapturedIntent(record ftlmetadatarecordreader.Observation, capture ftleraseroleevidence.RetainedIntent) error {
	if record.Slot.State != ftlmappingrecordpage.Committed || record.Slot.Family != ftlmetadatarecordslot.EraseIntent || record.Slot.Mapping != (ftlmappingrecord.Record{}) {
		return ftlprotectederaseintent.ErrIntentRequired
	}
	intent := record.Slot.EraseIntent
	if intent.Sequence != capture.Sequence {
		return ftleraseroleevidence.ErrIntentSequenceMismatch
	}
	if intent.Block != capture.Block {
		return ftleraseroleevidence.ErrIntentBlockMismatch
	}
	if intent.CompletedErases != capture.CompletedErases {
		return ftleraseroleevidence.ErrIntentGenerationMismatch
	}
	if len(intent.Stale) != len(capture.Stale) {
		return ftleraseroleevidence.ErrInvalidEvidenceShape
	}
	for i := range intent.Stale {
		if intent.Stale[i] != capture.Stale[i] {
			return ftlprotectederaseintent.ErrStaleMaskMismatch
		}
	}
	return nil
}

func maskValues(pages, mask int) []bool {
	values := make([]bool, pages)
	for i := range values {
		values[i] = mask&(1<<i) != 0
	}
	return values
}

func randomMask(rng *rand.Rand, pages int) []bool {
	values := make([]bool, pages)
	for i := range values {
		values[i] = rng.Intn(2) == 1
	}
	return values
}

func randomNonzeroMask(rng *rand.Rand, pages int) []bool {
	values := randomMask(rng, pages)
	values[rng.Intn(pages)] = true
	return values
}
