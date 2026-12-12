package ftlterminalowner

import (
	"errors"
	"math/rand"
	"reflect"
	"testing"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const modelMaxSafeCompletedErases = uint64(9_007_199_254_740_991)

func TestQualifyOwnerAgainstRealReplayAndCapturedMedia(t *testing.T) {
	media, layout, profile, owner := makeReplayedCapture(t)
	beforeMedia := cloneMedia(media)
	beforeLayout := layout
	beforeProfile := profile
	beforeOwner := owner

	qualified, err := QualifyOwner(media, layout, profile, owner)
	if err != nil || qualified.Owner != owner || qualified.Kind != ReadableOwner || !reflect.DeepEqual(qualified.Bytes, []byte{0x31, 0x32, 0x33, 0x34}) {
		t.Fatalf("captured replay owner=%+v err=%v", qualified, err)
	}
	if media.Blocks[0].CompletedErases != 1 || !media.Blocks[2].IncompleteErase {
		t.Fatal("real capture did not retain reclaimed history and unrelated partial erase")
	}
	if media.Blocks[0].Pages[0].Programmed || media.Blocks[0].Pages[1].Programmed {
		t.Fatal("superseded publication pages were not reclaimed")
	}
	if !reflect.DeepEqual(media, beforeMedia) || layoutChanged(layout, beforeLayout) || !reflect.DeepEqual(profile, beforeProfile) || owner != beforeOwner {
		t.Fatal("qualification mutated a caller-owned input")
	}
}

func TestAllOnesProgrammedPageQualifiesAndReturnsDetachedBytes(t *testing.T) {
	device, err := ftlnandrelocation.NewWithEraseBlocks(1, 4, 4, 2, 2)
	if err != nil {
		t.Fatal(err)
	}
	device, receipt, err := device.Write(0, []byte{0xff, 0xff, 0xff, 0xff}, completeProgramCut())
	if err != nil || !receipt.Published || receipt.Physical != 0 {
		t.Fatalf("all-ones write receipt=%+v err=%v", receipt, err)
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	layout, _ := ftlmetadatalayout.New(2, 2, []int64{1})
	profile, _ := nandinservicereadfaults.New(2, 2)
	owner := ftlmappingreplayowners.Owner{Logical: 0, Physical: 0, PublicationSequence: 1}
	qualified, err := QualifyOwner(media, layout, profile, owner)
	if err != nil || qualified.Kind != ReadableOwner || !reflect.DeepEqual(qualified.Bytes, []byte{0xff, 0xff, 0xff, 0xff}) {
		t.Fatalf("all-ones programmed page=%+v err=%v", qualified, err)
	}
	qualified.Bytes[0] = 0
	if media.Blocks[0].Pages[0].Bytes[0] != 0xff {
		t.Fatal("returned page bytes alias the captured media")
	}
	media.Blocks[0].Pages[0].Bytes[1] = 0
	if qualified.Bytes[1] != 0xff {
		t.Fatal("captured input mutation changed returned page bytes")
	}
}

func TestPermanentUnreadabilityIsAnOwnerResult(t *testing.T) {
	media, layout, profile, owner := validEvidence()
	profile, err := profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	qualified, err := QualifyOwner(media, layout, profile, owner)
	if err != nil || qualified.Owner != owner || qualified.Kind != UnreadableOwner || qualified.Bytes != nil {
		t.Fatalf("permanent unreadability=%+v err=%v", qualified, err)
	}

	malformed := cloneMedia(media)
	malformed.Blocks[0].Pages[0].Programmed = false
	assertRefusal(t, malformed, layout, profile, owner, ErrPageNotProgrammed)
}

func TestValidationOrderAndTypedRefusals(t *testing.T) {
	media, layout, profile, owner := validEvidence()
	var zeroLayout ftlmetadatalayout.Layout
	var zeroProfile nandinservicereadfaults.Profile

	assertRefusal(t, media, zeroLayout, zeroProfile, ftlmappingreplayowners.Owner{Logical: -1, Physical: -1}, ftlmetadatalayout.ErrUnconfigured)
	invalidMedia := cloneMedia(media)
	invalidMedia.LogicalPages = 0
	assertRefusal(t, invalidMedia, layout, zeroProfile, ftlmappingreplayowners.Owner{Logical: -1}, ErrInvalidMediaGeometry)
	for _, mutate := range []func(*ftlnandrelocation.MediaObservation){
		func(candidate *ftlnandrelocation.MediaObservation) { candidate.LogicalPages = 65 },
		func(candidate *ftlnandrelocation.MediaObservation) { candidate.LogicalPages = 4 },
		func(candidate *ftlnandrelocation.MediaObservation) { candidate.PagesPerBlock = 1 },
		func(candidate *ftlnandrelocation.MediaObservation) { candidate.Blocks = candidate.Blocks[:1] },
		func(candidate *ftlnandrelocation.MediaObservation) { candidate.PageBytes = 65_537 },
		func(candidate *ftlnandrelocation.MediaObservation) {
			candidate.MaxCompletedErases = modelMaxSafeCompletedErases + 1
		},
	} {
		candidate := cloneMedia(media)
		mutate(&candidate)
		assertRefusal(t, candidate, layout, profile, owner, ErrInvalidMediaGeometry)
	}
	assertRefusal(t, media, layout, zeroProfile, ftlmappingreplayowners.Owner{Logical: -1}, nandinservicereadfaults.ErrUnconfigured)
	mismatchProfile, _ := nandinservicereadfaults.New(3, 2)
	assertRefusal(t, media, layout, mismatchProfile, ftlmappingreplayowners.Owner{Logical: -1}, ErrReadFaultGeometryMismatch)

	badAddress := owner
	badAddress.Logical = -1
	badAddress.Physical = -1
	badAddress.PublicationSequence = 0
	assertRefusal(t, media, layout, profile, badAddress, ErrInvalidLogicalOwner)
	badAddress = owner
	badAddress.Physical = -1
	badAddress.PublicationSequence = 0
	assertRefusal(t, media, layout, profile, badAddress, ErrInvalidPhysicalOwner)
	badAddress = owner
	badAddress.PublicationSequence = 0
	assertRefusal(t, media, layout, profile, badAddress, ErrZeroPublicationSequence)

	metadataLayout, _ := ftlmetadatalayout.New(2, 2, []int64{0})
	metadataEvidence := cloneMedia(media)
	metadataEvidence.Blocks[0].Pages = nil
	assertRefusal(t, metadataEvidence, metadataLayout, profile, owner, ErrMetadataOwner)

	tooFewRows := cloneMedia(media)
	tooFewRows.Blocks[0].Pages = tooFewRows.Blocks[0].Pages[:1]
	assertRefusal(t, tooFewRows, layout, profile, owner, ErrMalformedPhysicalEvidence)
	tooManyErases := cloneMedia(media)
	tooManyErases.Blocks[0].CompletedErases = media.MaxCompletedErases + 1
	assertRefusal(t, tooManyErases, layout, profile, owner, ErrMalformedPhysicalEvidence)
	wrongWidth := cloneMedia(media)
	wrongWidth.Blocks[0].Pages[0].Bytes = []byte{1}
	assertRefusal(t, wrongWidth, layout, profile, owner, ErrMalformedPhysicalEvidence)
}

func TestSelectedEvidencePrecedenceAndNonselectedIsolation(t *testing.T) {
	media, layout, profile, owner := validEvidence()
	incomplete := cloneMedia(media)
	incomplete.Blocks[0].IncompleteErase = true
	incomplete.Blocks[0].CompletedErases++
	incomplete.Blocks[0].Pages[0].Programmed = false
	assertRefusal(t, incomplete, layout, profile, owner, ErrIncompleteErase)

	generation := cloneMedia(media)
	generation.Blocks[0].CompletedErases = 1
	generation.Blocks[0].Pages[0].Programmed = false
	assertRefusal(t, generation, layout, profile, owner, ErrEraseGenerationMismatch)

	unprogrammed := cloneMedia(media)
	unprogrammed.Blocks[0].Pages[0].Programmed = false
	assertRefusal(t, unprogrammed, layout, profile, owner, ErrPageNotProgrammed)

	// The selected-row gate does not validate unrelated blocks. That full-image
	// invariant belongs to the later reopen qualification layer.
	otherBlockMalformed := cloneMedia(media)
	otherBlockMalformed.Blocks[1].Pages = nil
	qualified, err := QualifyOwner(otherBlockMalformed, layout, profile, owner)
	if err != nil || qualified.Kind != ReadableOwner {
		t.Fatalf("unselected malformed block affected target qualification: %+v/%v", qualified, err)
	}

	unavailable, _ := profile.MarkUnavailable(0)
	selectedMalformed := cloneMedia(media)
	selectedMalformed.Blocks[0].Pages[0].Programmed = false
	assertRefusal(t, selectedMalformed, layout, unavailable, owner, ErrPageNotProgrammed)
}

func TestMediaAndOwnerBoundsAtMaximumSupportedLayout(t *testing.T) {
	blocks := make([]nandblockerasecuts.Block, 128)
	blocks[0] = nandblockerasecuts.Block{Pages: []nandblockerasecuts.Page{{Bytes: bytesOf(65_536, 0x7a), Programmed: true}}}
	media := ftlnandrelocation.MediaObservation{
		LogicalPages: 64, PagesPerBlock: 1, PageBytes: 65_536,
		MaxCompletedErases: modelMaxSafeCompletedErases, Blocks: blocks,
	}
	metadata := make([]int64, 1)
	metadata[0] = 127
	layout, err := ftlmetadatalayout.New(128, 1, metadata)
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(128, 1)
	if err != nil {
		t.Fatal(err)
	}
	owner := ftlmappingreplayowners.Owner{Logical: 63, Physical: 0, PublicationSequence: 1, CompletedErases: modelMaxSafeCompletedErases}
	media.Blocks[0].CompletedErases = modelMaxSafeCompletedErases
	qualified, err := QualifyOwner(media, layout, profile, owner)
	if err != nil || qualified.Kind != ReadableOwner || len(qualified.Bytes) != 65_536 {
		t.Fatalf("max supported evidence result=%+v err=%v", qualified, err)
	}

	for _, bad := range []ftlmappingreplayowners.Owner{
		{Logical: -1, Physical: 0, PublicationSequence: 1},
		{Logical: 64, Physical: 0, PublicationSequence: 1},
		{Logical: 0, Physical: -1, PublicationSequence: 1},
		{Logical: 0, Physical: 128, PublicationSequence: 1},
		{Logical: int64(^uint64(0) >> 1), Physical: 0, PublicationSequence: 1},
		{Logical: 0, Physical: int64(^uint64(0) >> 1), PublicationSequence: 1},
	} {
		_, err := QualifyOwner(media, layout, profile, bad)
		if err == nil {
			t.Fatalf("invalid signed/max owner accepted: %+v", bad)
		}
	}
}

func TestBoundedCoordinateModel(t *testing.T) {
	media, layout, profile, base := validEvidence()
	for logical := int64(-1); logical <= 2; logical++ {
		for physical := int64(-1); physical <= 4; physical++ {
			for sequence := uint64(0); sequence <= 1; sequence++ {
				owner := base
				owner.Logical, owner.Physical, owner.PublicationSequence = logical, physical, sequence
				assertMatchesModel(t, media, layout, profile, owner)
			}
		}
	}
}

func TestSeededEvidenceHistoriesMatchIndependentModel(t *testing.T) {
	media, layout, profile, owner := validEvidence()
	for _, seed := range []int64{0x5445524d494e414c, 0x4f574e4552000001, 0x4f574e4552000002, 0x4f574e4552000003} {
		rng := rand.New(rand.NewSource(seed))
		for step := 0; step < 1_000; step++ {
			candidate := cloneMedia(media)
			candidateOwner := owner
			candidateProfile := profile
			candidateLayout := layout
			switch rng.Intn(8) {
			case 0:
				candidateOwner.Logical = int64(rng.Intn(4) - 1)
			case 1:
				candidateOwner.Physical = int64(rng.Intn(6) - 1)
			case 2:
				candidateOwner.PublicationSequence = uint64(rng.Intn(2))
			case 3:
				candidate.Blocks[0].CompletedErases = uint64(rng.Intn(4))
			case 4:
				candidate.Blocks[0].IncompleteErase = rng.Intn(2) == 0
			case 5:
				candidate.Blocks[0].Pages[0].Programmed = rng.Intn(2) == 0
			case 6:
				if rng.Intn(2) == 0 {
					candidateProfile, _ = profile.MarkUnavailable(0)
				} else {
					candidateProfile = nandinservicereadfaults.Profile{}
				}
			case 7:
				if rng.Intn(2) == 0 {
					candidateLayout, _ = ftlmetadatalayout.New(2, 2, []int64{0})
				} else {
					candidate.Blocks[0].Pages = candidate.Blocks[0].Pages[:1]
				}
			}
			assertMatchesModel(t, candidate, candidateLayout, candidateProfile, candidateOwner)
		}
	}
}

func FuzzSelectedOwnerEvidence(f *testing.F) {
	for _, seed := range [][]byte{
		{0, 0, 1, 0, 0, 0}, {1, 2, 3, 4, 5, 6, 7}, {0xff, 0x80, 0x01, 0xfe},
	} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 64 {
			return
		}
		media, layout, profile, owner := validEvidence()
		for index, value := range input {
			switch index % 12 {
			case 0:
				owner.Logical = int64(int8(value))
			case 1:
				owner.Physical = int64(int8(value))
			case 2:
				owner.PublicationSequence = uint64(value)
			case 3:
				media.LogicalPages = int64(value)
			case 4:
				media.PagesPerBlock = int64(value)
			case 5:
				media.PageBytes = int(value)
			case 6:
				media.MaxCompletedErases = uint64(value)
			case 7:
				media.Blocks[0].IncompleteErase = value&1 != 0
			case 8:
				media.Blocks[0].CompletedErases = uint64(value)
			case 9:
				media.Blocks[0].Pages[0].Programmed = value&1 != 0
			case 10:
				width := int(value % 5)
				media.Blocks[0].Pages[0].Bytes = bytesOf(width, value)
			case 11:
				if value&1 == 0 {
					media.Blocks[0].Pages = media.Blocks[0].Pages[:1]
				}
			}
		}
		assertMatchesModel(t, media, layout, profile, owner)
	})
}

type decision struct {
	kind   OwnerKind
	owner  ftlmappingreplayowners.Owner
	bytes  []byte
	status error
}

func modelQualify(media ftlnandrelocation.MediaObservation, layout ftlmetadatalayout.Layout,
	profile nandinservicereadfaults.Profile, owner ftlmappingreplayowners.Owner) decision {
	width, reserved, err := layout.BlockFence()
	if err != nil {
		return decision{status: err}
	}
	blocks := int64(len(media.Blocks))
	if media.LogicalPages < 1 || media.LogicalPages > 64 || media.PagesPerBlock != width || width < 1 ||
		blocks != int64(len(reserved)) || blocks == 0 || media.PageBytes < 1 || media.PageBytes > 65_536 ||
		media.MaxCompletedErases > modelMaxSafeCompletedErases {
		return decision{status: ErrInvalidMediaGeometry}
	}
	physicalPages := blocks * width
	if media.LogicalPages >= physicalPages {
		return decision{status: ErrInvalidMediaGeometry}
	}
	profileBlocks, profileWidth := profile.Geometry()
	if profileBlocks == 0 {
		return decision{status: nandinservicereadfaults.ErrUnconfigured}
	}
	if profileBlocks != int(blocks) || int64(profileWidth) != width {
		return decision{status: ErrReadFaultGeometryMismatch}
	}
	if owner.Logical < 0 || owner.Logical >= media.LogicalPages {
		return decision{status: ErrInvalidLogicalOwner}
	}
	if owner.Physical < 0 || owner.Physical >= physicalPages {
		return decision{status: ErrInvalidPhysicalOwner}
	}
	if owner.PublicationSequence == 0 {
		return decision{status: ErrZeroPublicationSequence}
	}
	block, page := owner.Physical/width, owner.Physical%width
	if reserved[int(block)] {
		return decision{status: ErrMetadataOwner}
	}
	physicalBlock := media.Blocks[int(block)]
	if len(physicalBlock.Pages) != int(width) || physicalBlock.CompletedErases > media.MaxCompletedErases {
		return decision{status: ErrMalformedPhysicalEvidence}
	}
	physicalPage := physicalBlock.Pages[int(page)]
	if len(physicalPage.Bytes) != media.PageBytes {
		return decision{status: ErrMalformedPhysicalEvidence}
	}
	if physicalBlock.IncompleteErase {
		return decision{status: ErrIncompleteErase}
	}
	if physicalBlock.CompletedErases != owner.CompletedErases {
		return decision{status: ErrEraseGenerationMismatch}
	}
	if !physicalPage.Programmed {
		return decision{status: ErrPageNotProgrammed}
	}
	if err := profile.CheckRead(int(block), int(page)); errors.Is(err, nandinservicereadfaults.ErrBlockUnavailable) {
		return decision{owner: owner, kind: UnreadableOwner}
	} else if err != nil {
		return decision{status: err}
	}
	return decision{owner: owner, kind: ReadableOwner, bytes: append([]byte(nil), physicalPage.Bytes...)}
}

func assertMatchesModel(t *testing.T, media ftlnandrelocation.MediaObservation,
	layout ftlmetadatalayout.Layout, profile nandinservicereadfaults.Profile,
	owner ftlmappingreplayowners.Owner) {
	t.Helper()
	want := modelQualify(media, layout, profile, owner)
	got, err := QualifyOwner(media, layout, profile, owner)
	if !errors.Is(err, want.status) || got.Kind != want.kind || got.Owner != want.owner || !reflect.DeepEqual(got.Bytes, want.bytes) {
		t.Fatalf("owner=%+v got=%+v/%v want=%+v/%v", owner, got, err, want, want.status)
	}
}

func assertRefusal(t *testing.T, media ftlnandrelocation.MediaObservation,
	layout ftlmetadatalayout.Layout, profile nandinservicereadfaults.Profile,
	owner ftlmappingreplayowners.Owner, want error) {
	t.Helper()
	got, err := QualifyOwner(media, layout, profile, owner)
	if !errors.Is(err, want) || !reflect.DeepEqual(got, QualifiedOwner{}) {
		t.Fatalf("refusal got=%+v/%v want=%v", got, err, want)
	}
}

func layoutChanged(left, right ftlmetadatalayout.Layout) bool {
	leftWidth, leftBlocks, leftErr := left.BlockFence()
	rightWidth, rightBlocks, rightErr := right.BlockFence()
	return leftErr != rightErr || leftWidth != rightWidth || !reflect.DeepEqual(leftBlocks, rightBlocks)
}

func validEvidence() (ftlnandrelocation.MediaObservation, ftlmetadatalayout.Layout,
	nandinservicereadfaults.Profile, ftlmappingreplayowners.Owner) {
	media := ftlnandrelocation.MediaObservation{
		LogicalPages: 1, PagesPerBlock: 2, PageBytes: 2, MaxCompletedErases: 2,
		Blocks: []nandblockerasecuts.Block{
			{Pages: []nandblockerasecuts.Page{{Bytes: []byte{0x21, 0x22}, Programmed: true}, {Bytes: []byte{0xff, 0xff}}}},
			{Pages: []nandblockerasecuts.Page{{Bytes: []byte{0xff, 0xff}}, {Bytes: []byte{0xff, 0xff}}}},
		},
	}
	layout, _ := ftlmetadatalayout.New(2, 2, []int64{1})
	profile, _ := nandinservicereadfaults.New(2, 2)
	owner := ftlmappingreplayowners.Owner{Logical: 0, Physical: 0, PublicationSequence: 1, CompletedErases: 0}
	return media, layout, profile, owner
}

func makeReplayedCapture(t *testing.T) (ftlnandrelocation.MediaObservation,
	ftlmetadatalayout.Layout, nandinservicereadfaults.Profile,
	ftlmappingreplayowners.Owner) {
	t.Helper()
	device, err := ftlnandrelocation.NewWithEraseBlocks(2, 8, 4, 2, 3)
	if err != nil {
		t.Fatal(err)
	}
	programs := [][]byte{{0x11, 0x12, 0x13, 0x14}, {0x21, 0x22, 0x23, 0x24}, {0x31, 0x32, 0x33, 0x34}, {0x41, 0x42, 0x43, 0x44}}
	logicalPages := []int64{0, 1, 0, 1}
	physicalPages := make([]int64, len(programs))
	for index, payload := range programs {
		var receipt ftlnandrelocation.Receipt
		device, receipt, err = device.Write(logicalPages[index], payload, completeProgramCut())
		if err != nil || !receipt.Published {
			t.Fatalf("capture write %d=%+v/%v", index, receipt, err)
		}
		physicalPages[index] = receipt.Physical
	}
	device, _, err = device.EraseBlock(0, nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
	if err != nil {
		t.Fatalf("reclaim superseded publication: %v", err)
	}
	device, _, err = device.ProgramUnownedPage(2, 0, []byte{0xaa, 0xbb, 0xcc, 0xdd}, completeProgramCut())
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.EraseBlock(2, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0})
	if err != nil {
		t.Fatalf("partial unrelated erase: %v", err)
	}

	owners, err := ftlmappingreplayowners.New(2, 8)
	if err != nil {
		t.Fatal(err)
	}
	records := []ftlmappingrecord.Record{
		{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: physicalPages[0]},
		{Kind: ftlmappingrecord.Publish, Sequence: 2, Logical: 1, Physical: physicalPages[1]},
		{Kind: ftlmappingrecord.Publish, Sequence: 3, Logical: 0, Physical: physicalPages[2], PriorPublication: 1},
		{Kind: ftlmappingrecord.Publish, Sequence: 4, Logical: 1, Physical: physicalPages[3], PriorPublication: 2},
	}
	for _, record := range records {
		owners, _, err = ftlmappingreplayowners.Apply(owners, record)
		if err != nil {
			t.Fatal(err)
		}
	}
	owner, present, err := owners.LookupOwner(0)
	if err != nil || !present || owner.Physical != physicalPages[2] {
		t.Fatalf("current replay owner=%+v/%t/%v", owner, present, err)
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	layout, err := ftlmetadatalayout.New(4, 2, []int64{3})
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(4, 2)
	if err != nil {
		t.Fatal(err)
	}
	return media, layout, profile, owner
}

func cloneMedia(media ftlnandrelocation.MediaObservation) ftlnandrelocation.MediaObservation {
	copyMedia := media
	copyMedia.Blocks = make([]nandblockerasecuts.Block, len(media.Blocks))
	for blockIndex, block := range media.Blocks {
		copyMedia.Blocks[blockIndex] = block
		copyMedia.Blocks[blockIndex].Pages = make([]nandblockerasecuts.Page, len(block.Pages))
		for pageIndex, page := range block.Pages {
			copyMedia.Blocks[blockIndex].Pages[pageIndex] = page
			copyMedia.Blocks[blockIndex].Pages[pageIndex].Bytes = append([]byte(nil), page.Bytes...)
		}
	}
	return copyMedia
}

func bytesOf(length int, value byte) []byte {
	result := make([]byte, length)
	for index := range result {
		result[index] = value
	}
	return result
}
func completeProgramCut() ftlnandrelocation.Cut {
	return ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
}
