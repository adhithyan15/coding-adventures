package ftlcheckpointbankpublicationplan

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"encoding/json"
	"os"
	"reflect"
	"testing"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlcheckpointfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func testArea(t testing.TB, pagesPerBlock int64) ftlcheckpointlayout.Layout {
	t.Helper()
	metadata, err := ftlmetadatalayout.New(4, pagesPerBlock, []int64{0, 1})
	if err != nil {
		t.Fatal(err)
	}
	area, err := ftlcheckpointlayout.New(metadata, []int64{0}, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	return area
}

func emptySnapshot() ftlcheckpointrecord.Record {
	return ftlcheckpointrecord.Record{LogicalPages: 2, PhysicalPages: 4}
}

func TestPlanWritesFragmentsThenGuardedAuthorityAndDetachedSuffix(t *testing.T) {
	area := testArea(t, 3)
	snapshot := emptySnapshot()
	frame, err := ftlcheckpointrecord.Encode(snapshot)
	if err != nil {
		t.Fatal(err)
	}
	reservation, err := area.Reserve(ftlcheckpointlayout.BankA, int64(len(frame)), 1)
	if err != nil {
		t.Fatal(err)
	}
	plan, err := Compose(area, ftlcheckpointlayout.BankA, 7, snapshot, 1)
	if err != nil {
		t.Fatal(err)
	}
	packed, err := ftlcheckpointfragments.Pack(frame)
	if err != nil {
		t.Fatal(err)
	}
	if len(plan.Writes) != len(packed)+1 || !reflect.DeepEqual(plan.Suffix, reservation.Suffix) {
		t.Fatalf("plan shape=%#v reservation=%#v", plan, reservation)
	}
	if !reflect.DeepEqual(plan.Suffix, []ftlcheckpointlayout.Slot{{Block: 0, Page: 2}}) {
		t.Fatalf("suffix=%v", plan.Suffix)
	}
	for index, page := range packed {
		if plan.Writes[index].Slot != reservation.Fragments[index] || plan.Writes[index].Payload != page {
			t.Fatalf("fragment write %d = %#v want coordinate %v payload %x", index, plan.Writes[index], reservation.Fragments[index], page)
		}
	}
	last := plan.Writes[len(plan.Writes)-1]
	if last.Slot != reservation.Authority {
		t.Fatalf("authority must be last after fragments: %v want %v", last.Slot, reservation.Authority)
	}
	authority, state, err := ftlcheckpointauthoritypage.Inspect(nandpageprogramcuts.PageState{Bytes: last.Payload[:], Programmed: true})
	wantChecksum := binary.LittleEndian.Uint32(frame[len(frame)-ftlcheckpointrecord.ChecksumSize:])
	wantAuthority := ftlcheckpointbankauthority.Record{Bank: 0, Generation: 7, CheckpointLength: uint32(len(frame)), CheckpointChecksum: wantChecksum}
	if err != nil || state != ftlmappingrecordpage.Committed || authority != wantAuthority {
		t.Fatalf("authority=%#v state=%v err=%v want=%#v", authority, state, err, wantAuthority)
	}
	for i := range plan.Suffix {
		plan.Suffix[i] = ftlcheckpointlayout.Slot{Block: 9, Page: 9}
	}
	if !reflect.DeepEqual(reservation.Suffix, []ftlcheckpointlayout.Slot{{Block: 0, Page: 2}}) {
		t.Fatal("plan suffix aliases layout reservation")
	}
}

func TestAuthorityBindsTrailingFTLCChecksumNotWholeFrame(t *testing.T) {
	area := testArea(t, 16)
	makeSnapshot := func(stale bool) ftlcheckpointrecord.Record {
		physicalPages := int64(4)
		if stale {
			physicalPages = 5
		}
		last := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent, EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 0, Stale: []bool{stale, true}}}
		return ftlcheckpointrecord.Record{LogicalPages: 2, PhysicalPages: physicalPages, Last: last, HasLast: true}
	}
	var checksums []uint32
	for _, stale := range []bool{false, true} {
		snapshot := makeSnapshot(stale)
		frame, err := ftlcheckpointrecord.Encode(snapshot)
		if err != nil {
			t.Fatal(err)
		}
		plan, err := Compose(area, ftlcheckpointlayout.BankB, 3, snapshot, 0)
		if err != nil {
			t.Fatal(err)
		}
		authority := plan.Writes[len(plan.Writes)-1].Payload
		got := binary.LittleEndian.Uint32(authority[28:32])
		want := binary.LittleEndian.Uint32(frame[len(frame)-4:])
		if got != want {
			t.Fatalf("authority checksum=%08x want trailing checksum %08x", got, want)
		}
		if len(frame) != 68 {
			t.Fatalf("same-width FTLC frame length=%d want 68", len(frame))
		}
		checksums = append(checksums, got)
	}
	if checksums[0] == checksums[1] {
		t.Fatalf("same-width distinct snapshots unexpectedly share the bound FTLC checksum %08x", checksums[0])
	}
}

func TestNestedFTLECRCMayShareOuterFTLCTrailer(t *testing.T) {
	frames := make([][]byte, 0, 2)
	for _, stale := range []bool{false, true} {
		snapshot := ftlcheckpointrecord.Record{
			LogicalPages:  2,
			PhysicalPages: 4,
			Last: ftlmetadatarecordslot.Observation{
				State:  ftlmappingrecordpage.Committed,
				Family: ftlmetadatarecordslot.EraseIntent,
				EraseIntent: ftleraseroleevidence.RetainedIntent{
					Sequence: 1,
					Block:    0,
					Stale:    []bool{stale, true},
				},
			},
			HasLast: true,
		}
		frame, err := ftlcheckpointrecord.Encode(snapshot)
		if err != nil {
			t.Fatal(err)
		}
		frames = append(frames, frame)
	}
	if bytes.Equal(frames[0], frames[1]) {
		t.Fatal("different valid FTLE payloads produced identical FTLC frames")
	}
	first := binary.LittleEndian.Uint32(frames[0][len(frames[0])-4:])
	second := binary.LittleEndian.Uint32(frames[1][len(frames[1])-4:])
	if first != second {
		t.Fatalf("expected nested CRC residue to share FTLC trailer, got %08x and %08x", first, second)
	}
}

func TestExactCapacityAndMaximumCheckpoint(t *testing.T) {
	empty := emptySnapshot()
	plan, err := Compose(testArea(t, 3), ftlcheckpointlayout.BankA, 1, empty, 1)
	if err != nil || len(plan.Writes) != 2 || len(plan.Suffix) != 1 {
		t.Fatalf("exact-fit plan=%#v err=%v", plan, err)
	}
	if plan, err := Compose(testArea(t, 3), ftlcheckpointlayout.BankA, 1, empty, 2); !reflect.DeepEqual(plan, Plan{}) || err != ftlcheckpointlayout.ErrInsufficientSpace {
		t.Fatalf("overfull plan=%#v err=%v", plan, err)
	}
	frames := checkpointGoldenFrames(t)
	maximum, err := ftlcheckpointrecord.Decode(frames["full-64-owner-frame"])
	if err != nil {
		t.Fatal(err)
	}
	plan, err = Compose(testArea(t, 25), ftlcheckpointlayout.BankB, 9, maximum, 0)
	if err != nil {
		t.Fatalf("maximum exact-fit plan: %v", err)
	}
	if len(frames["full-64-owner-frame"]) != ftlcheckpointrecord.MaxFrameSize || len(plan.Writes) != 25 || plan.Writes[24].Slot != (ftlcheckpointlayout.Slot{Block: 1, Page: 24}) {
		t.Fatalf("maximum exact-fit plan: frame=%d writes=%d last=%v", len(frames["full-64-owner-frame"]), len(plan.Writes), plan.Writes[len(plan.Writes)-1].Slot)
	}
}

func TestExactLowerErrorPrecedenceAndZeroPlans(t *testing.T) {
	valid := emptySnapshot()
	bad := ftlcheckpointrecord.Record{LogicalPages: 0, PhysicalPages: 4}
	for _, test := range []struct {
		name       string
		bank       ftlcheckpointlayout.Bank
		generation uint64
		snapshot   ftlcheckpointrecord.Record
		slots      int64
		want       error
	}{
		{"snapshot before invalid bank", ftlcheckpointlayout.Bank(7), 0, bad, -1, ftlpagemap.ErrInvalidGeometry},
		{"reservation before generation", ftlcheckpointlayout.Bank(7), 0, valid, -1, ftlcheckpointlayout.ErrInvalidBank},
		{"capacity before generation", ftlcheckpointlayout.BankA, 0, valid, 2, ftlcheckpointlayout.ErrInsufficientSpace},
		{"authority generation", ftlcheckpointlayout.BankA, 0, valid, 0, ftlcheckpointbankauthority.ErrGeneration},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := Compose(testArea(t, 3), test.bank, test.generation, test.snapshot, test.slots)
			if !reflect.DeepEqual(got, Plan{}) || err != test.want {
				t.Fatalf("Compose=%#v err=%v want zero/%v", got, err, test.want)
			}
		})
	}
}

func TestRealProgramTransitionsAndBothFamilies(t *testing.T) {
	last := ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}}
	for _, snapshot := range []ftlcheckpointrecord.Record{
		emptySnapshot(),
		{LogicalPages: 2, PhysicalPages: 4, HasLast: true, Last: last, Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 2, PublicationSequence: 1}}},
		{LogicalPages: 2, PhysicalPages: 4, HasLast: true, Last: ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent, EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: 1, Block: 0, Stale: []bool{true, false}}}},
	} {
		plan, err := Compose(testArea(t, 24), ftlcheckpointlayout.BankA, 2, snapshot, 0)
		if err != nil {
			t.Fatal(err)
		}
		for _, write := range plan.Writes {
			outcome, err := nandpageprogramcuts.Apply(53, erasedPage(), write.Payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			if err != nil || !outcome.Acknowledged || !outcome.State.Programmed {
				t.Fatalf("program %#v: %#v %v", write.Slot, outcome, err)
			}
			if write.Slot == plan.Writes[len(plan.Writes)-1].Slot {
				if _, state, inspectErr := ftlcheckpointauthoritypage.Inspect(outcome.State); inspectErr != nil || state != ftlmappingrecordpage.Committed {
					t.Fatalf("authority state=%v err=%v", state, inspectErr)
				}
			} else if _, state, inspectErr := ftlmappingrecordpage.InspectEnvelope(outcome.State); inspectErr != nil || state != ftlmappingrecordpage.Committed {
				t.Fatalf("fragment state=%v err=%v", state, inspectErr)
			}
		}
	}
}

func TestCleanAuthorityLastControl(t *testing.T) {
	plan, err := Compose(testArea(t, 5), ftlcheckpointlayout.BankA, 1, emptySnapshot(), 2)
	if err != nil {
		t.Fatal(err)
	}
	reservation, err := testArea(t, 5).Reserve(ftlcheckpointlayout.BankA, 16, 2)
	if err != nil {
		t.Fatal(err)
	}
	if len(plan.Writes) != 2 || plan.Writes[0].Slot != reservation.Fragments[0] || plan.Writes[1].Slot != reservation.Authority {
		t.Fatalf("authority must be last after fragments: %#v", plan.Writes)
	}
}

func TestCleanTrailingChecksumControl(t *testing.T) {
	snapshot := emptySnapshot()
	frame, err := ftlcheckpointrecord.Encode(snapshot)
	if err != nil {
		t.Fatal(err)
	}
	plan, err := Compose(testArea(t, 3), ftlcheckpointlayout.BankA, 1, snapshot, 1)
	if err != nil {
		t.Fatalf("compose plan: %v", err)
	}
	got := binary.LittleEndian.Uint32(plan.Writes[len(plan.Writes)-1].Payload[28:32])
	want := binary.LittleEndian.Uint32(frame[len(frame)-4:])
	if got != want {
		t.Fatalf("authority must bind trailing FTLC checksum: got=%08x want=%08x", got, want)
	}
}

type checkpointGoldenDocument struct {
	Frames []struct {
		Name     string `json:"name"`
		FrameHex string `json:"frame_hex"`
	} `json:"frames"`
}

func checkpointGoldenFrames(t testing.TB) map[string][]byte {
	t.Helper()
	data, err := os.ReadFile("../ftl-metadata-checkpoint-record/testdata/golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var doc checkpointGoldenDocument
	if err := json.Unmarshal(data, &doc); err != nil {
		t.Fatal(err)
	}
	frames := make(map[string][]byte, len(doc.Frames))
	for _, item := range doc.Frames {
		frame, err := hex.DecodeString(item.FrameHex)
		if err != nil {
			t.Fatal(err)
		}
		frames[item.Name] = frame
	}
	return frames
}

func erasedPage() nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, 53)}
}

func FuzzComposeCapacity(f *testing.F) {
	f.Add(byte(1), byte(0), byte(0))
	f.Add(byte(0), byte(2), byte(1))
	f.Add(byte(7), byte(1), byte(3))
	f.Fuzz(func(t *testing.T, bankByte, suffixByte, generationByte byte) {
		area := testArea(t, 4)
		bank := ftlcheckpointlayout.Bank(bankByte % 3)
		plan, err := Compose(area, bank, uint64(generationByte), emptySnapshot(), int64(suffixByte%4))
		if err != nil && !reflect.DeepEqual(plan, Plan{}) {
			t.Fatal("refusal returned a partial plan")
		}
	})
}
