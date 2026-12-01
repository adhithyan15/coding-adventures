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

func TestComposeFramedSuccessorMatchesLegacyVersionOnePlans(t *testing.T) {
	snapshots := []ftlcheckpointrecord.Record{
		emptySnapshot(),
		{
			LogicalPages:  2,
			PhysicalPages: 4,
			HasLast:       true,
			Last: ftlmetadatarecordslot.Observation{
				State:  ftlmappingrecordpage.Committed,
				Family: ftlmetadatarecordslot.Mapping,
				Mapping: ftlmappingrecord.Record{
					Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2,
				},
			},
			Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 2, PublicationSequence: 1}},
		},
	}
	for _, snapshot := range snapshots {
		frame, err := ftlcheckpointrecord.Encode(snapshot)
		if err != nil {
			t.Fatal(err)
		}
		for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
			for _, test := range []struct {
				generation uint64
				pages      int64
				suffix     int64
			}{
				{generation: 2, pages: 5, suffix: 1},
				{generation: ^uint64(0), pages: 8, suffix: 0},
			} {
				area := testArea(t, test.pages)
				legacy, err := ComposeSuccessor(area, bank, test.generation, snapshot, test.suffix, Predecessor{Generation: test.generation - 1, LeadErases: 7})
				if err != nil {
					t.Fatalf("ComposeSuccessor bank=%d generation=%d: %v", bank, test.generation, err)
				}
				binding := inspectPlanAuthority(t, legacy)
				framed, err := ComposeFramedSuccessor(area, bank, test.generation, frame, binding.Authority.MixedSequence, test.suffix, Predecessor{Generation: test.generation - 1, LeadErases: 7})
				if err != nil || !reflect.DeepEqual(framed, legacy) {
					t.Fatalf("framed v1 parity bank=%d generation=%d: err=%v", bank, test.generation, err)
				}
				if len(frame) != int(binding.Authority.CheckpointLength) || binary.LittleEndian.Uint32(frame[len(frame)-4:]) != binding.Authority.CheckpointChecksum {
					t.Fatal("legacy authority did not bind exact frame trailer")
				}
				legacyPages := make([]nandpageprogramcuts.PageState, len(framed.Writes)-1)
				for i, write := range legacy.Writes[:len(legacy.Writes)-1] {
					legacyPages[i] = nandpageprogramcuts.PageState{Bytes: append([]byte(nil), write.Payload[:]...), Programmed: true}
				}
				unpacked, err := ftlcheckpointfragments.Unpack(int64(len(frame)), legacyPages)
				if err != nil || !bytes.Equal(unpacked, frame) {
					t.Fatalf("legacy version-one physical read = %x, %v", unpacked, err)
				}
				other := ComposeSuccessorMust(t, area, bank, test.generation, snapshot, test.suffix, Predecessor{Generation: test.generation - 1, LeadErases: 7})
				for i := range framed.Writes {
					framed.Writes[i].Payload[0] ^= 0xff
				}
				if !reflect.DeepEqual(legacy, other) {
					t.Fatal("framed plan mutation affected another publication plan")
				}
			}
		}
	}
}

func TestComposeFramedSuccessorUsesCanonicalVersionTwoPhysicalVectors(t *testing.T) {
	vectors := []struct {
		name  string
		hex   string
		bank  ftlcheckpointlayout.Bank
		mixed uint64
	}{
		{"min", "46544c43020101020000000046544c520100000101000000000000000200000000000000000000000000000001000000000000000000000000000000a8b77515f142c2f9", ftlcheckpointlayout.BankA, 1},
		{"mixed", "46544c43020103060200000046544c5201002a0908070605040302018070605040302010ab89674523010000120100000000000000000000000000006cc8ca9600047b0000000000000000000000000000000201c801000000000000ab89674523010000558b127b", ftlcheckpointlayout.BankB, 0x0102030405060708},
	}
	for _, vector := range vectors {
		t.Run(vector.name, func(t *testing.T) {
			frame, err := hex.DecodeString(vector.hex)
			if err != nil {
				t.Fatal(err)
			}
			generation := uint64(9)
			predecessor := Predecessor{Generation: generation - 1, LeadErases: 3}
			plan, err := ComposeFramedSuccessor(testArea(t, 25), vector.bank, generation, frame, vector.mixed, 2, predecessor)
			if err != nil {
				t.Fatalf("ComposeFramedSuccessor: %v", err)
			}
			wantPages := independentFramePages(frame)
			if len(plan.Writes) != len(wantPages)+1 {
				t.Fatalf("writes=%d, want %d fragments plus authority", len(plan.Writes), len(wantPages))
			}
			for i, page := range wantPages {
				if plan.Writes[i].Payload != page {
					t.Fatalf("fragment %d differs from independent physical vector", i)
				}
			}
			reservation, err := testArea(t, 25).Reserve(vector.bank, int64(len(frame)), 2)
			if err != nil {
				t.Fatal(err)
			}
			if plan.Writes[len(wantPages)].Slot != reservation.Authority || !reflect.DeepEqual(plan.Suffix, reservation.Suffix) {
				t.Fatalf("authority/suffix placement = %v / %v, reservation %v / %v", plan.Writes[len(wantPages)].Slot, plan.Suffix, reservation.Authority, reservation.Suffix)
			}
			binding := inspectPlanAuthority(t, plan)
			wantAuthority := ftlcheckpointbankauthority.Record{
				Bank: uint8(vector.bank), Generation: generation, MixedSequence: vector.mixed,
				CheckpointLength: uint32(len(frame)), CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-4:]),
			}
			if binding.Authority != wantAuthority || binding.PredecessorGeneration != predecessor.Generation || binding.PredecessorLeadErases != predecessor.LeadErases {
				t.Fatalf("authority binding=%#v, want %#v and predecessor %#v", binding, wantAuthority, predecessor)
			}
			frame[0] ^= 0xff
			for index, want := range wantPages {
				if plan.Writes[index].Payload != want {
					t.Fatalf("plan fragment %d aliases caller frame", index)
				}
			}
		})
	}
}

func TestComposeFramedSuccessorRefusalOrderAndZeroPlans(t *testing.T) {
	area := testArea(t, 3)
	frame, err := hex.DecodeString("46544c43020101020000000046544c520100000101000000000000000200000000000000000000000000000001000000000000000000000000000000a8b77515f142c2f9")
	if err != nil {
		t.Fatal(err)
	}
	for _, test := range []struct {
		name        string
		bank        ftlcheckpointlayout.Bank
		generation  uint64
		frame       []byte
		suffix      int64
		predecessor Predecessor
		want        error
	}{
		{"invalid bank before short frame and suffix", ftlcheckpointlayout.Bank(7), 0, frame[:8], -1, Predecessor{}, ftlcheckpointlayout.ErrInvalidBank},
		{"frame size before suffix", ftlcheckpointlayout.BankA, 0, frame[:8], -1, Predecessor{}, ftlcheckpointlayout.ErrFrameSize},
		{"suffix before generation", ftlcheckpointlayout.BankA, 0, frame, -1, Predecessor{}, ftlcheckpointlayout.ErrSuffixCount},
		{"capacity before generation", ftlcheckpointlayout.BankA, 0, frame, 2, Predecessor{}, ftlcheckpointlayout.ErrInsufficientSpace},
		{"generation after reservation", ftlcheckpointlayout.BankA, 0, frame, 0, Predecessor{Generation: 1}, ftlcheckpointbankauthority.ErrGeneration},
		{"predecessor generation", ftlcheckpointlayout.BankA, 9, frame, 0, Predecessor{}, ftlcheckpointbankauthority.ErrPredecessorGeneration},
		{"predecessor adjacency", ftlcheckpointlayout.BankA, 9, frame, 0, Predecessor{Generation: 2}, ftlcheckpointbankauthority.ErrGenerationAdjacency},
		{"predecessor wear", ftlcheckpointlayout.BankA, 9, frame, 0, Predecessor{Generation: 8, LeadErases: 1 << 53}, ftlcheckpointbankauthority.ErrPredecessorEraseCount},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := ComposeFramedSuccessor(area, test.bank, test.generation, test.frame, 0, test.suffix, test.predecessor)
			if !reflect.DeepEqual(got, Plan{}) || err != test.want {
				t.Fatalf("ComposeFramedSuccessor=%#v,%v want zero/%v", got, err, test.want)
			}
		})
	}
}

func TestComposeFramedSuccessorAuthorityCuts(t *testing.T) {
	frame, err := hex.DecodeString("46544c43020101020000000046544c520100000101000000000000000200000000000000000000000000000001000000000000000000000000000000a8b77515f142c2f9")
	if err != nil {
		t.Fatal(err)
	}
	plan, err := ComposeFramedSuccessor(testArea(t, 8), ftlcheckpointlayout.BankB, 4, frame, 2, 0, Predecessor{Generation: 3, LeadErases: 2})
	if err != nil {
		t.Fatal(err)
	}
	fragmentStates := make([]nandpageprogramcuts.PageState, len(plan.Writes)-1)
	for i, write := range plan.Writes[:len(plan.Writes)-1] {
		outcome, err := nandpageprogramcuts.Apply(ftlcheckpointfragments.SlotSize, erasedPage(), write.Payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil || !outcome.Acknowledged {
			t.Fatalf("fragment %d program: %+v %v", i, outcome, err)
		}
		fragmentStates[i] = outcome.State
	}
	assembled, err := ftlcheckpointfragments.UnpackFrame(int64(len(frame)), fragmentStates)
	if err != nil || !bytes.Equal(assembled, frame) {
		t.Fatalf("fragment recovery=%x/%v", assembled, err)
	}
	write := plan.Writes[len(plan.Writes)-1]
	for prefix := 0; prefix < ftlcheckpointauthoritypage.SlotSize; prefix++ {
		outcome, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(), write.Payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
		if err != nil || outcome.Acknowledged {
			t.Fatalf("authority prefix %d = %+v, %v", prefix, outcome, err)
		}
		binding, state, inspectErr := ftlcheckpointauthoritypage.InspectVersioned(outcome.State)
		if inspectErr != nil || state != ftlmappingrecordpage.Spent || binding != (ftlcheckpointauthoritypage.Binding{}) {
			t.Fatalf("authority prefix %d visible as %#v/%v/%v", prefix, binding, state, inspectErr)
		}
	}
	for _, cut := range []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}, {Kind: nandpageprogramcuts.AfterMedia}, {Kind: nandpageprogramcuts.Complete}} {
		outcome, err := nandpageprogramcuts.Apply(ftlcheckpointauthoritypage.SlotSize, erasedPage(), write.Payload[:], cut)
		if err != nil {
			t.Fatalf("authority cut %#v: %v", cut, err)
		}
		binding, state, inspectErr := ftlcheckpointauthoritypage.InspectVersioned(outcome.State)
		wantState := ftlmappingrecordpage.Committed
		if cut.Kind == nandpageprogramcuts.BeforeAccept {
			wantState = ftlmappingrecordpage.Erased
		}
		if inspectErr != nil || state != wantState {
			t.Fatalf("authority cut %#v = %#v/%v/%v", cut, binding, state, inspectErr)
		}
		if wantState == ftlmappingrecordpage.Committed && binding != inspectPlanAuthority(t, plan) {
			t.Fatalf("authority cut %#v published %#v", cut, binding)
		}
	}
}

func TestCleanFramedAuthorityLastControl(t *testing.T) {
	frame, err := hex.DecodeString("46544c43020101020000000046544c520100000101000000000000000200000000000000000000000000000001000000000000000000000000000000a8b77515f142c2f9")
	if err != nil {
		t.Fatal(err)
	}
	plan, err := ComposeFramedSuccessor(testArea(t, 6), ftlcheckpointlayout.BankA, 2, frame, 2, 1, Predecessor{Generation: 1})
	if err != nil {
		t.Fatal(err)
	}
	reservation, err := testArea(t, 6).Reserve(ftlcheckpointlayout.BankA, int64(len(frame)), 1)
	if err != nil {
		t.Fatal(err)
	}
	if len(plan.Writes) != len(reservation.Fragments)+1 || plan.Writes[len(plan.Writes)-1].Slot != reservation.Authority {
		t.Fatalf("framed authority must be final write: %#v", plan.Writes)
	}
}

func TestCleanFramedTrailingChecksumControl(t *testing.T) {
	frame, err := hex.DecodeString("46544c43020101020000000046544c520100000101000000000000000200000000000000000000000000000001000000000000000000000000000000a8b77515f142c2f9")
	if err != nil {
		t.Fatal(err)
	}
	plan, err := ComposeFramedSuccessor(testArea(t, 6), ftlcheckpointlayout.BankA, 2, frame, 2, 0, Predecessor{Generation: 1})
	if err != nil {
		t.Fatal(err)
	}
	binding := inspectPlanAuthority(t, plan)
	if got, want := binding.Authority.CheckpointChecksum, binary.LittleEndian.Uint32(frame[len(frame)-4:]); got != want {
		t.Fatalf("framed authority must bind trailing checkpoint checksum: got=%08x want=%08x", got, want)
	}
}

func FuzzComposeFramedSuccessor(f *testing.F) {
	for _, hexFrame := range []string{
		"46544c43020101020000000046544c520100000101000000000000000200000000000000000000000000000001000000000000000000000000000000a8b77515f142c2f9",
		"46544c43020103060200000046544c5201002a0908070605040302018070605040302010ab89674523010000120100000000000000000000000000006cc8ca9600047b0000000000000000000000000000000201c801000000000000ab89674523010000558b127b",
	} {
		frame, _ := hex.DecodeString(hexFrame)
		f.Add(frame, byte(0), uint64(1), byte(0), byte(0))
	}
	f.Add(make([]byte, 16), byte(1), uint64(0), byte(1), byte(1))
	f.Fuzz(func(t *testing.T, frame []byte, bankByte byte, sequence uint64, suffixByte, generationByte byte) {
		area := testArea(t, 25)
		bank := ftlcheckpointlayout.Bank(bankByte % 3)
		generation := uint64(generationByte) + 2
		suffix := int64(suffixByte % 3)
		predecessor := Predecessor{Generation: generation - 1, LeadErases: uint64(suffixByte)}
		plan, err := ComposeFramedSuccessor(area, bank, generation, frame, sequence, suffix, predecessor)
		reservation, reserveErr := area.Reserve(bank, int64(len(frame)), suffix)
		if reserveErr != nil {
			if err != reserveErr || !reflect.DeepEqual(plan, Plan{}) {
				t.Fatalf("reservation refusal precedence: plan=%#v err=%v want zero/%v", plan, err, reserveErr)
			}
			return
		}
		minimum := ftlcheckpointrecord.HeaderSize + ftlcheckpointrecord.ChecksumSize
		if len(frame) < minimum || len(frame) > ftlcheckpointrecord.MaxFrameSize {
			if err != ftlcheckpointfragments.ErrFrameWidth || !reflect.DeepEqual(plan, Plan{}) {
				t.Fatalf("frame width refusal: plan=%#v err=%v", plan, err)
			}
			return
		}
		if err != nil {
			t.Fatalf("valid framed successor refused: %v", err)
		}
		wantPages := independentFramePages(frame)
		if len(plan.Writes) != len(wantPages)+1 {
			t.Fatalf("write count=%d want %d", len(plan.Writes), len(wantPages)+1)
		}
		for index, want := range wantPages {
			if plan.Writes[index].Slot != reservation.Fragments[index] || plan.Writes[index].Payload != want {
				t.Fatalf("fragment %d differs from independent plan", index)
			}
		}
		if plan.Writes[len(wantPages)].Slot != reservation.Authority || !equalSlots(plan.Suffix, reservation.Suffix) {
			t.Fatal("authority or suffix coordinates differ from reservation")
		}
		binding := inspectPlanAuthority(t, plan)
		if binding.Authority.MixedSequence != sequence || binding.Authority.CheckpointLength != uint32(len(frame)) || binding.Authority.CheckpointChecksum != binary.LittleEndian.Uint32(frame[len(frame)-4:]) || binding.PredecessorGeneration != predecessor.Generation || binding.PredecessorLeadErases != predecessor.LeadErases {
			t.Fatalf("framed authority mismatch: %#v", binding)
		}
	})
}

func equalSlots(left, right []ftlcheckpointlayout.Slot) bool {
	if len(left) != len(right) {
		return false
	}
	for i := range left {
		if left[i] != right[i] {
			return false
		}
	}
	return true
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

func inspectPlanAuthority(t testing.TB, plan Plan) ftlcheckpointauthoritypage.Binding {
	t.Helper()
	if len(plan.Writes) == 0 {
		t.Fatal("plan has no authority write")
	}
	last := plan.Writes[len(plan.Writes)-1]
	page := nandpageprogramcuts.PageState{Bytes: append([]byte(nil), last.Payload[:]...), Programmed: true}
	binding, state, err := ftlcheckpointauthoritypage.InspectVersioned(page)
	if err != nil || state != ftlmappingrecordpage.Committed {
		t.Fatalf("authority inspect=%#v/%v/%v", binding, state, err)
	}
	return binding
}

func ComposeSuccessorMust(t testing.TB, area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, snapshot ftlcheckpointrecord.Record, suffixSlots int64, predecessor Predecessor) Plan {
	t.Helper()
	plan, err := ComposeSuccessor(area, bank, generation, snapshot, suffixSlots, predecessor)
	if err != nil {
		t.Fatal(err)
	}
	return plan
}

func independentFramePages(frame []byte) [][ftlcheckpointfragments.SlotSize]byte {
	count := (len(frame) + ftlcheckpointfragments.PayloadSize - 1) / ftlcheckpointfragments.PayloadSize
	pages := make([][ftlcheckpointfragments.SlotSize]byte, count)
	for i := range pages {
		for j := 0; j < ftlcheckpointfragments.PayloadSize; j++ {
			pages[i][j] = 0xff
		}
		start := i * ftlcheckpointfragments.PayloadSize
		end := start + ftlcheckpointfragments.PayloadSize
		if end > len(frame) {
			end = len(frame)
		}
		copy(pages[i][:], frame[start:end])
		pages[i][ftlcheckpointfragments.PayloadSize] = 0
	}
	return pages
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
