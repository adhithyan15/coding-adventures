package ftlcheckpointbankreplacement

import (
	"errors"
	"reflect"
	"testing"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlcheckpointbankmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-mount"
	ftleraseintentselector "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-selector"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlcheckpointfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlcheckpointbanklayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatadevice "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-device"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlterminalowner "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-terminal-owner"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

type mountedFixture struct {
	device  ftlnandrelocation.Device
	media   ftlnandrelocation.MediaObservation
	layout  ftlmetadatalayout.Layout
	profile nandinservicereadfaults.Profile
	mounted ftlcheckpointbankmount.State
}

func newMountedFixture(t *testing.T) mountedFixture {
	t.Helper()
	device, err := ftlnandrelocation.NewWithEraseBlocks(2, 8, 53, 2, 8)
	if err != nil {
		t.Fatal(err)
	}
	metadata, err := ftlmetadatalayout.New(4, 2, []int64{0, 1})
	if err != nil {
		t.Fatal(err)
	}
	banks, err := ftlcheckpointbanklayout.New(metadata, []int64{0}, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(4, 2)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := ftlcheckpointrecord.Encode(ftlcheckpointrecord.Record{LogicalPages: 2, PhysicalPages: 8})
	if err != nil {
		t.Fatal(err)
	}
	fragments, err := ftlcheckpointfragments.Pack(frame)
	if err != nil {
		t.Fatal(err)
	}
	for bank, block := range []int64{0, 1} {
		for page, fragment := range fragments {
			device, _, err = device.ProgramUnownedPage(block, int64(page), fragment[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
			if err != nil {
				t.Fatal(err)
			}
		}
		authority := ftlcheckpointbankauthority.Record{
			Bank:               uint8(bank),
			Generation:         uint64(bank + 4),
			CheckpointLength:   uint32(len(frame)),
			CheckpointChecksum: uint32(frame[len(frame)-4]) | uint32(frame[len(frame)-3])<<8 | uint32(frame[len(frame)-2])<<16 | uint32(frame[len(frame)-1])<<24,
		}
		page, err := ftlcheckpointauthoritypage.Program(erasedPage(), authority, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
		device, _, err = device.ProgramUnownedPage(block, 1, page.State.Bytes, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	read := func(slot ftlcheckpointbanklayout.Slot) (nandpageprogramcuts.PageState, error) {
		page := media.Blocks[int(slot.Block)].Pages[int(slot.Page)]
		return nandpageprogramcuts.PageState{Bytes: page.Bytes, Programmed: page.Programmed}, nil
	}
	mounted, err := ftlcheckpointbankmount.Mount(banks, read)
	if err != nil {
		t.Fatal(err)
	}
	return mountedFixture{device: device, media: media, layout: metadata, profile: profile, mounted: mounted}
}

func erasedPage() nandpageprogramcuts.PageState {
	bytes := make([]byte, 53)
	for i := range bytes {
		bytes[i] = 0xff
	}
	return nandpageprogramcuts.PageState{Bytes: bytes}
}

func TestPrepareUsesActualNANDMountedState(t *testing.T) {
	fixture := newMountedFixture(t)
	before, err := fixture.device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	mediaInput := cloneMedia(fixture.media)
	mountedInput := cloneMounted(fixture.mounted)
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != nil {
		t.Fatal(err)
	}
	if got.Target != ftlcheckpointbanklayout.BankA || got.Generation != 6 {
		t.Fatalf("replacement must alternate banks and increment generation: %#v", got)
	}
	if got.Snapshot.LogicalPages != 2 || got.Snapshot.PhysicalPages != 8 || got.Snapshot.HasLast || len(got.Snapshot.Owners) != 0 {
		t.Fatalf("snapshot = %#v", got.Snapshot)
	}
	after, err := fixture.device.ObserveMedia()
	if err != nil || !reflect.DeepEqual(after, before) {
		t.Fatalf("Prepare changed physical input: err=%v", err)
	}
	if !reflect.DeepEqual(fixture.media, mediaInput) || !reflect.DeepEqual(fixture.mounted, mountedInput) {
		t.Fatal("Prepare mutated caller-owned evidence")
	}
}

func cloneMedia(input ftlnandrelocation.MediaObservation) ftlnandrelocation.MediaObservation {
	output := input
	output.Blocks = append([]nandblockerasecuts.Block(nil), input.Blocks...)
	for block := range output.Blocks {
		output.Blocks[block].Pages = append([]nandblockerasecuts.Page(nil), input.Blocks[block].Pages...)
		for page := range output.Blocks[block].Pages {
			output.Blocks[block].Pages[page].Bytes = append([]byte(nil), input.Blocks[block].Pages[page].Bytes...)
		}
	}
	return output
}

func cloneMounted(input ftlcheckpointbankmount.State) ftlcheckpointbankmount.State {
	output := input
	output.Owners = append([]ftlmappingreplayowners.Owner(nil), input.Owners...)
	output.SuffixIntents = append([]ftleraseroleevidence.RetainedIntent(nil), input.SuffixIntents...)
	for index := range output.SuffixIntents {
		output.SuffixIntents[index].Stale = append([]bool(nil), input.SuffixIntents[index].Stale...)
	}
	output.Last.EraseIntent.Stale = append([]bool(nil), input.Last.EraseIntent.Stale...)
	return output
}

func TestPrepareChecksIntentGenerations(t *testing.T) {
	fixture := newMountedFixture(t)
	fixture.media.Blocks[2].CompletedErases = 2
	base := fixture.mounted
	intent := func(generation uint64) ftleraseroleevidence.RetainedIntent {
		return ftleraseroleevidence.RetainedIntent{Sequence: 9, Block: 2, CompletedErases: generation, Stale: []bool{true, false}}
	}
	for _, test := range []struct {
		name string
		gen  uint64
		want error
	}{
		{"older settled", 1, nil},
		{"current live", 2, ftlmetadatadevice.ErrCheckpointUnsettledErase},
		{"future", 3, ftleraseintentselector.ErrFutureIntentGeneration},
	} {
		t.Run(test.name, func(t *testing.T) {
			mounted := base
			mounted.SuffixIntents = []ftleraseroleevidence.RetainedIntent{intent(test.gen)}
			got, err := Prepare(mounted, fixture.media, fixture.layout, fixture.profile)
			if err != test.want {
				t.Fatalf("Prepare error = %v, want %v", err, test.want)
			}
			if err != nil && !reflect.DeepEqual(got, Replacement{}) {
				t.Fatalf("refusal returned %#v", got)
			}
		})
	}
}

func TestPrepareChecksLastIntentBeforeSuffix(t *testing.T) {
	fixture := newMountedFixture(t)
	fixture.media.Blocks[2].CompletedErases = 2
	fixture.mounted.HasLast = true
	fixture.mounted.Authority.MixedSequence = 10
	fixture.mounted.Last = ftlmetadatarecordslot.Observation{
		State:  ftlmappingrecordpage.Committed,
		Family: ftlmetadatarecordslot.EraseIntent,
		EraseIntent: ftleraseroleevidence.RetainedIntent{
			Sequence: 10, Block: 2, CompletedErases: 2, Stale: []bool{true, false},
		},
	}
	fixture.mounted.SuffixIntents = []ftleraseroleevidence.RetainedIntent{{Sequence: 9, Block: 99, CompletedErases: 0}}
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != ftlmetadatadevice.ErrCheckpointUnsettledErase || !reflect.DeepEqual(got, Replacement{}) {
		t.Fatalf("Prepare = %#v, %v", got, err)
	}
}

func TestPrepareKeepsSuffixIntentsInPhysicalOrderWhenLastIsLaterIntent(t *testing.T) {
	fixture := newMountedFixture(t)
	fixture.media.Blocks[2].CompletedErases = 2
	fixture.mounted.Authority.MixedSequence = 7
	fixture.mounted.HasLast = true
	fixture.mounted.Last = ftlmetadatarecordslot.Observation{
		State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent,
		EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: 9, Block: 2, CompletedErases: 2, Stale: []bool{true, false}},
	}
	fixture.mounted.SuffixIntents = []ftleraseroleevidence.RetainedIntent{
		{Sequence: 8, Block: 99, CompletedErases: 0},
		{Sequence: 9, Block: 2, CompletedErases: 2, Stale: []bool{true, false}},
	}
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != ftleraseintentselector.ErrInvalidTarget || !reflect.DeepEqual(got, Replacement{}) {
		t.Fatalf("first physical suffix refusal = %#v, %v", got, err)
	}
}

func TestPrepareValidatesAuthorityAndExhaustion(t *testing.T) {
	fixture := newMountedFixture(t)
	for _, test := range []struct {
		name string
		edit func(*ftlcheckpointbankmount.State)
		want error
	}{
		{"bad bank", func(m *ftlcheckpointbankmount.State) { m.Authority.Bank = 2 }, ErrMountedAuthority},
		{"zero generation", func(m *ftlcheckpointbankmount.State) { m.Authority.Generation = 0 }, ErrMountedAuthority},
		{"max generation", func(m *ftlcheckpointbankmount.State) { m.Authority.Generation = ^uint64(0) }, ErrGenerationExhausted},
	} {
		t.Run(test.name, func(t *testing.T) {
			mounted := fixture.mounted
			test.edit(&mounted)
			got, err := Prepare(mounted, fixture.media, fixture.layout, fixture.profile)
			if err != test.want || !reflect.DeepEqual(got, Replacement{}) {
				t.Fatalf("Prepare = %#v, %v; want zero, %v", got, err, test.want)
			}
		})
	}
}

func TestPrepareChoosesBankBFromAuthorityBankA(t *testing.T) {
	fixture := newMountedFixture(t)
	fixture.mounted.Authority.Bank = uint8(ftlcheckpointbanklayout.BankA)
	fixture.mounted.Authority.Generation = 12
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != nil || got.Target != ftlcheckpointbanklayout.BankB || got.Generation != 13 {
		t.Fatalf("bank A replacement = %#v, %v", got, err)
	}
}

func TestPrepareRejectsIncompleteErase(t *testing.T) {
	fixture := newMountedFixture(t)
	fixture.media.Blocks[2].IncompleteErase = true
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != ftlmetadatadevice.ErrCheckpointUnsettledErase || !reflect.DeepEqual(got, Replacement{}) {
		t.Fatalf("Prepare = %#v, %v", got, err)
	}
}

func TestPrepareRejectsUnreadableCurrentOwner(t *testing.T) {
	device, err := ftlnandrelocation.NewWithEraseBlocks(2, 8, 53, 2, 8)
	if err != nil {
		t.Fatal(err)
	}
	bytes := make([]byte, 53)
	for i := range bytes {
		bytes[i] = 0x5a
	}
	device, _, err = device.ProgramUnownedPage(2, 0, bytes, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	metadata, _ := ftlmetadatalayout.New(4, 2, []int64{0, 1})
	profile, _ := nandinservicereadfaults.New(4, 2)
	profile, _ = profile.MarkUnavailable(2)
	mounted := ftlcheckpointbankmount.State{
		Authority:    ftlcheckpointbankauthority.Record{Bank: 0, Generation: 1},
		LogicalPages: 2, PhysicalPages: 8,
		Owners: []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 4, PublicationSequence: 1}},
	}
	got, err := Prepare(mounted, media, metadata, profile)
	var ownerErr ftlmetadatadevice.UnsettledOwnerError
	if !errors.As(err, &ownerErr) || ownerErr.Logical != 0 || !reflect.DeepEqual(got, Replacement{}) {
		t.Fatalf("Prepare = %#v, %v", got, err)
	}
}

func TestPreparePreservesMalformedOwnerRefusal(t *testing.T) {
	fixture := newMountedFixture(t)
	fixture.mounted.Owners = []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 4, PublicationSequence: 1}}
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if !errors.Is(err, ftlterminalowner.ErrPageNotProgrammed) || !reflect.DeepEqual(got, Replacement{}) {
		t.Fatalf("malformed owner = %#v, %v", got, err)
	}
}

func TestPrepareValidatesIntentTargetAndDimensions(t *testing.T) {
	fixture := newMountedFixture(t)
	fixture.mounted.SuffixIntents = []ftleraseroleevidence.RetainedIntent{{Sequence: 7, Block: -1, Stale: []bool{true, false}}}
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != ftleraseintentselector.ErrInvalidTarget || !reflect.DeepEqual(got, Replacement{}) {
		t.Fatalf("invalid target = %#v, %v", got, err)
	}
	fixture = newMountedFixture(t)
	fixture.mounted.SuffixIntents = []ftleraseroleevidence.RetainedIntent{{Sequence: 7, Block: 0, Stale: []bool{true, false}}}
	got, err = Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != ftleraseintentselector.ErrInvalidTarget || !reflect.DeepEqual(got, Replacement{}) {
		t.Fatalf("metadata target = %#v, %v", got, err)
	}
	fixture = newMountedFixture(t)
	fixture.mounted.PhysicalPages--
	got, err = Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != ErrMountedGeometry || !reflect.DeepEqual(got, Replacement{}) {
		t.Fatalf("geometry = %#v, %v", got, err)
	}
}

func TestPreparePreservesCheckpointCodecRefusal(t *testing.T) {
	fixture := newMountedFixture(t)
	fixture.mounted.HasLast = true
	fixture.mounted.Last = ftlmetadatarecordslot.Observation{Family: ftlmetadatarecordslot.Family(99)}
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != ftlmetadatareplayorder.ErrShape || !reflect.DeepEqual(got, Replacement{}) {
		t.Fatalf("codec refusal = %#v, %v", got, err)
	}
}

func TestPrepareDetachesLastIntentAndOwners(t *testing.T) {
	fixture := newMountedFixture(t)
	device, _, err := fixture.device.ProgramUnownedPage(2, 0, make([]byte, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.EraseBlock(2, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	last := ftleraseroleevidence.RetainedIntent{Sequence: 7, Block: 2, CompletedErases: 0, Stale: []bool{true, false}}
	fixture.mounted.HasLast = true
	fixture.mounted.Authority.MixedSequence = 7
	fixture.mounted.Last = ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent, EraseIntent: last}
	fixture.mounted.Owners = []ftlmappingreplayowners.Owner{{Logical: 0, Physical: 4, PublicationSequence: 1, CompletedErases: 1}}
	// Give the owner a matching programmed page so the physical qualifier accepts it.
	device, _, err = device.ProgramUnownedPage(2, 0, make([]byte, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	fixture.device = device
	fixture.media, err = fixture.device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != nil {
		t.Fatal(err)
	}
	got.Snapshot.Owners[0].Physical = 5
	got.Snapshot.Last.EraseIntent.Stale[0] = false
	if fixture.mounted.Owners[0].Physical != 4 || !fixture.mounted.Last.EraseIntent.Stale[0] {
		t.Fatal("returned snapshot aliases mounted evidence")
	}
}

func TestCleanDetachedSnapshotControl(t *testing.T) {
	fixture := newMountedFixture(t)
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != nil || got.Generation != fixture.mounted.Authority.Generation+1 || got.Target == ftlcheckpointbanklayout.Bank(fixture.mounted.Authority.Bank) {
		t.Fatalf("control = %#v, %v", got, err)
	}
}

func TestCleanOlderIntentControl(t *testing.T) {
	fixture := newMountedFixture(t)
	fixture.media.Blocks[2].CompletedErases = 2
	fixture.mounted.SuffixIntents = []ftleraseroleevidence.RetainedIntent{{Sequence: 1, Block: 2, CompletedErases: 1, Stale: []bool{true, false}}}
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != nil || got.Generation != fixture.mounted.Authority.Generation+1 {
		t.Fatalf("older intent should be settled: %#v, %v", got, err)
	}
}

func TestPrepareChecksCheckpointIntentBeforeSuffixInPhysicalOrder(t *testing.T) {
	fixture := newMountedFixture(t)
	fixture.media.Blocks[2].CompletedErases = 3
	fixture.mounted.SuffixIntents = []ftleraseroleevidence.RetainedIntent{
		{Sequence: 5, Block: 99, CompletedErases: 0},
		{Sequence: 6, Block: 2, CompletedErases: 3},
	}
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != ftleraseintentselector.ErrInvalidTarget || !reflect.DeepEqual(got, Replacement{}) {
		t.Fatalf("first suffix refusal = %#v, %v", got, err)
	}
}

func TestPrepareChecksLaterSuffixIntentAfterCheckpointWatermark(t *testing.T) {
	fixture := newMountedFixture(t)
	fixture.media.Blocks[2].CompletedErases = 4
	fixture.mounted.Authority.MixedSequence = 7
	fixture.mounted.HasLast = true
	fixture.mounted.Last = ftlmetadatarecordslot.Observation{
		State:   ftlmappingrecordpage.Committed,
		Family:  ftlmetadatarecordslot.Mapping,
		Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 9, Logical: 0, Physical: 4},
	}
	fixture.mounted.SuffixIntents = []ftleraseroleevidence.RetainedIntent{{Sequence: 8, Block: 2, CompletedErases: 4, Stale: []bool{true, false}}}
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != ftlmetadatadevice.ErrCheckpointUnsettledErase || !reflect.DeepEqual(got, Replacement{}) {
		t.Fatalf("later suffix intent = %#v, %v", got, err)
	}
}

func TestCleanRejectsCurrentIntentControl(t *testing.T) {
	fixture := newMountedFixture(t)
	fixture.media.Blocks[2].CompletedErases = 2
	fixture.mounted.SuffixIntents = []ftleraseroleevidence.RetainedIntent{{Sequence: 4, Block: 2, CompletedErases: 2, Stale: []bool{true, false}}}
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != ftlmetadatadevice.ErrCheckpointUnsettledErase || !reflect.DeepEqual(got, Replacement{}) {
		t.Fatalf("current erase intent must refuse before replacement: %#v, %v", got, err)
	}
}

func TestCleanAlternatesBankControl(t *testing.T) {
	fixture := newMountedFixture(t)
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != nil || got.Target == ftlcheckpointbanklayout.Bank(fixture.mounted.Authority.Bank) || got.Generation != fixture.mounted.Authority.Generation+1 {
		t.Fatalf("replacement must alternate banks: %#v, %v", got, err)
	}
}

func FuzzPrepareIntentDecision(f *testing.F) {
	f.Add(uint64(1), int64(2), uint64(0), uint8(0))
	f.Add(uint64(2), int64(2), uint64(0), uint8(1))
	f.Add(^uint64(0), int64(-1), uint64(4), uint8(2))
	f.Fuzz(func(t *testing.T, sequence uint64, block int64, generation uint64, staleMask uint8) {
		fixture := newMountedFixture(t)
		fixture.media.Blocks[2].CompletedErases = 3
		stale := []bool{staleMask&1 != 0, staleMask&2 != 0}
		fixture.mounted.SuffixIntents = []ftleraseroleevidence.RetainedIntent{{
			Sequence: sequence, Block: block, CompletedErases: generation, Stale: stale,
		}}
		got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
		if err != nil && !reflect.DeepEqual(got, Replacement{}) {
			t.Fatalf("refusal returned %#v: %v", got, err)
		}
	})
}

func TestSnapshotCodecAdmitsDetachedResult(t *testing.T) {
	fixture := newMountedFixture(t)
	got, err := Prepare(fixture.mounted, fixture.media, fixture.layout, fixture.profile)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := ftlcheckpointrecord.Encode(got.Snapshot)
	if err != nil {
		t.Fatal(err)
	}
	decoded, err := ftlcheckpointrecord.Decode(frame)
	if err != nil || !reflect.DeepEqual(decoded, got.Snapshot) {
		t.Fatalf("encoded result decode = %#v, %v", decoded, err)
	}
}
