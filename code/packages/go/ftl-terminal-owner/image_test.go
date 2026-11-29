package ftlterminalowner

import (
	"errors"
	"reflect"
	"strings"
	"testing"

	ftlmappingreplayowners "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-replay-owners"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

func imageEvidence() (ftlnandrelocation.MediaObservation, ftlmetadatalayout.Layout,
	nandinservicereadfaults.Profile, []ftlmappingreplayowners.Owner) {
	media := ftlnandrelocation.MediaObservation{
		LogicalPages: 2, PagesPerBlock: 2, PageBytes: 2, MaxCompletedErases: 2,
		Blocks: []nandblockerasecuts.Block{
			{Pages: []nandblockerasecuts.Page{{Bytes: []byte{0xff, 0xff}}, {Bytes: []byte{0xff, 0xff}}}},
			{Pages: []nandblockerasecuts.Page{{Bytes: []byte{0x11, 0x12}, Programmed: true}, {Bytes: []byte{0xff, 0xff}, Programmed: true}}},
			{Pages: []nandblockerasecuts.Page{{Bytes: []byte{0x21, 0x22}, Programmed: true}, {Bytes: []byte{0xff, 0xff}}}},
			{Pages: []nandblockerasecuts.Page{{Bytes: []byte{0x31, 0x32}, Programmed: true}, {Bytes: []byte{0xff, 0xff}}}, IncompleteErase: true},
		},
	}
	layout, _ := ftlmetadatalayout.New(4, 2, []int64{0})
	profile, _ := nandinservicereadfaults.New(4, 2)
	profile, _ = profile.MarkUnavailable(2)
	owners := []ftlmappingreplayowners.Owner{
		{Logical: 0, Physical: 2, PublicationSequence: 1},
		{Logical: 1, Physical: 4, PublicationSequence: 2},
	}
	return media, layout, profile, owners
}

func TestQualifyImageEmptyReplayClassifiesEveryPhysicalPage(t *testing.T) {
	media, layout, profile, _ := imageEvidence()
	image, err := QualifyImage(media, layout, profile, nil)
	if err != nil {
		t.Fatal(err)
	}
	if len(image.Owners()) != 0 {
		t.Fatalf("empty replay returned owners: %+v", image.Owners())
	}
	want := []BlockRoles{
		{Block: 0, MetadataReserved: true, Pages: []PageRoles{{Role: MetadataPage}, {Role: MetadataPage}}},
		{Block: 1, Pages: []PageRoles{{Role: ProgrammedUnownedPage}, {Role: ProgrammedUnownedPage}}},
		{Block: 2, PermanentlyUnavailable: true, Pages: []PageRoles{{Role: ProgrammedUnownedPage, PermanentlyUnavailable: true}, {Role: ErasedUnownedPage, PermanentlyUnavailable: true}}},
		{Block: 3, IncompleteErase: true, Pages: []PageRoles{{Role: ProgrammedUnownedPage, IncompleteErase: true}, {Role: ErasedUnownedPage, IncompleteErase: true}}},
	}
	if got := image.Blocks(); !reflect.DeepEqual(got, want) {
		t.Fatalf("empty replay roles = %#v, want %#v", got, want)
	}
}

func TestQualifyImageOwnersBlockEvidenceAndDetachedSnapshots(t *testing.T) {
	media, layout, profile, owners := imageEvidence()
	image, err := QualifyImage(media, layout, profile, owners)
	if err != nil {
		t.Fatal(err)
	}
	qualified := image.Owners()
	if len(qualified) != 2 || qualified[0].Kind != ReadableOwner || !reflect.DeepEqual(qualified[0].Bytes, []byte{0x11, 0x12}) ||
		qualified[1].Kind != UnreadableOwner || qualified[1].Bytes != nil {
		t.Fatalf("qualified owners = %+v", qualified)
	}
	roles := image.Blocks()
	if roles[1].Pages[0].Role != ReadableOwnedPage || roles[1].Pages[1].Role != ProgrammedUnownedPage ||
		roles[2].Pages[0].Role != UnreadableOwnedPage || !roles[2].Pages[0].PermanentlyUnavailable ||
		roles[3].Pages[1].Role != ErasedUnownedPage || !roles[3].Pages[1].IncompleteErase {
		t.Fatalf("role coverage missing: %+v", roles)
	}
	if !image.Media().Blocks[1].Pages[1].Programmed || image.Media().Blocks[1].Pages[1].Bytes[0] != 0xff {
		t.Fatal("all-ones programmed marker was lost from the raw capture")
	}

	media.Blocks[1].Pages[0].Bytes[0] = 0
	owners[0].Logical = 99
	owners[1] = ftlmappingreplayowners.Owner{}
	if image.Media().Blocks[1].Pages[0].Bytes[0] != 0x11 || image.Owners()[0].Owner.Logical != 0 {
		t.Fatal("image retained caller-owned media or owner storage")
	}
	mediaSnapshot := image.Media()
	mediaSnapshot.Blocks[1].Pages[0].Bytes[1] = 0
	ownerSnapshot := image.Owners()
	ownerSnapshot[0].Bytes[0] = 0
	blockSnapshot := image.Blocks()
	blockSnapshot[3].Pages[1].Role = MetadataPage
	blockSnapshot[3].Pages[1].IncompleteErase = false
	if image.Media().Blocks[1].Pages[0].Bytes[1] != 0x12 || image.Owners()[0].Bytes[0] != 0x11 ||
		image.Blocks()[3].Pages[1].Role != ErasedUnownedPage || !image.Blocks()[3].Pages[1].IncompleteErase {
		t.Fatal("accessor result aliases private image evidence")
	}
}

func TestQualifyImageValidatesWholeMediaBeforeOwners(t *testing.T) {
	media, layout, profile, _ := imageEvidence()
	media.Blocks[3].Pages[1].Bytes[0] = 0
	image, err := QualifyImage(media, layout, profile, []ftlmappingreplayowners.Owner{{Logical: 99, Physical: 99}})
	if !errors.Is(err, ErrMalformedPhysicalEvidence) || !reflect.DeepEqual(image, Image{}) ||
		!strings.Contains(err.Error(), "block 3 page 1") {
		t.Fatalf("unrelated malformed row precedence image=%+v err=%v", image, err)
	}

	badBlock := cloneMedia(media)
	badBlock.Blocks[3].Pages = badBlock.Blocks[3].Pages[:1]
	_, err = QualifyImage(badBlock, layout, profile, nil)
	if !errors.Is(err, ErrMalformedPhysicalEvidence) || !strings.Contains(err.Error(), "block 3 page -1") {
		t.Fatalf("bad block shape error lacks coordinate: %v", err)
	}
}

func TestQualifyImageRetainsMultipleBlockFences(t *testing.T) {
	media, layout, profile, _ := imageEvidence()
	media.Blocks[2].IncompleteErase = true
	image, err := QualifyImage(media, layout, profile, nil)
	if err != nil {
		t.Fatal(err)
	}
	block := image.Blocks()[2]
	if !block.IncompleteErase || !block.PermanentlyUnavailable ||
		!block.Pages[1].IncompleteErase || !block.Pages[1].PermanentlyUnavailable || block.Pages[1].Role != ErasedUnownedPage {
		t.Fatalf("simultaneous block evidence lost: %+v", block)
	}
}

func TestQualifyImageOwnerOrderAndCollisionPrecedence(t *testing.T) {
	media, layout, profile, owners := imageEvidence()
	wrongOrder := []ftlmappingreplayowners.Owner{owners[1], owners[0]}
	image, err := QualifyImage(media, layout, profile, wrongOrder)
	if !errors.Is(err, ErrLogicalOwnerOrder) || !reflect.DeepEqual(image, Image{}) {
		t.Fatalf("logical ordering refusal=%+v/%v", image, err)
	}
	duplicatePhysical := []ftlmappingreplayowners.Owner{owners[0], {Logical: 1, Physical: owners[0].Physical, PublicationSequence: 2}}
	image, err = QualifyImage(media, layout, profile, duplicatePhysical)
	if !errors.Is(err, ErrDuplicatePhysicalOwner) || !reflect.DeepEqual(image, Image{}) {
		t.Fatalf("physical collision refusal=%+v/%v", image, err)
	}
	duplicateLogical := []ftlmappingreplayowners.Owner{owners[0], {Logical: owners[0].Logical, Physical: owners[0].Physical, PublicationSequence: 3}}
	image, err = QualifyImage(media, layout, profile, duplicateLogical)
	if !errors.Is(err, ErrLogicalOwnerOrder) || errors.Is(err, ErrDuplicatePhysicalOwner) || !reflect.DeepEqual(image, Image{}) {
		t.Fatalf("logical order must precede duplicate physical: %+v/%v", image, err)
	}
	invalidOwner := []ftlmappingreplayowners.Owner{{Logical: -1, Physical: -1}}
	image, err = QualifyImage(media, layout, profile, invalidOwner)
	if !errors.Is(err, ErrInvalidLogicalOwner) || !reflect.DeepEqual(image, Image{}) {
		t.Fatalf("owner typed precedence=%+v/%v", image, err)
	}
}

func TestQualifyImageBoundsOversizedOwnerListAndKeepsFirstRefusal(t *testing.T) {
	media, layout, profile, validOwners := imageEvidence()
	owners := make([]ftlmappingreplayowners.Owner, 65)
	owners[0] = validOwners[0]
	owners[1] = validOwners[1]
	owners[2] = ftlmappingreplayowners.Owner{Logical: 2, Physical: 2, PublicationSequence: 3}
	image, err := QualifyImage(media, layout, profile, owners)
	if !errors.Is(err, ErrInvalidLogicalOwner) || !strings.Contains(err.Error(), "owner 2") || !reflect.DeepEqual(image, Image{}) {
		t.Fatalf("oversized owner list changed refusal order: image=%+v err=%v", image, err)
	}
}

func TestQualifyImageConfigurationPrecedenceAndZeroValue(t *testing.T) {
	var zero Image
	if !reflect.DeepEqual(zero.Media(), ftlnandrelocation.MediaObservation{}) || len(zero.Owners()) != 0 || len(zero.Blocks()) != 0 {
		t.Fatalf("zero image snapshots are not empty: %+v/%+v/%+v", zero.Media(), zero.Owners(), zero.Blocks())
	}
	media, layout, _, owners := imageEvidence()
	var zeroLayout ftlmetadatalayout.Layout
	var zeroProfile nandinservicereadfaults.Profile
	if image, err := QualifyImage(media, zeroLayout, zeroProfile, owners); !errors.Is(err, ftlmetadatalayout.ErrUnconfigured) || !reflect.DeepEqual(image, Image{}) {
		t.Fatalf("layout refusal precedence = %+v/%v", image, err)
	}
	invalid := media
	invalid.LogicalPages = 0
	if image, err := QualifyImage(invalid, layout, zeroProfile, owners); !errors.Is(err, ErrInvalidMediaGeometry) || !reflect.DeepEqual(image, Image{}) {
		t.Fatalf("media refusal precedence = %+v/%v", image, err)
	}
	if image, err := QualifyImage(media, layout, zeroProfile, owners); !errors.Is(err, nandinservicereadfaults.ErrUnconfigured) || !reflect.DeepEqual(image, Image{}) {
		t.Fatalf("profile refusal precedence = %+v/%v", image, err)
	}
}

func TestQualifyImageFromRealReplayedPhysicalCapture(t *testing.T) {
	media, layout, profile, owner := makeReplayedCapture(t)
	image, err := QualifyImage(media, layout, profile, []ftlmappingreplayowners.Owner{owner})
	if err != nil {
		t.Fatal(err)
	}
	if image.Owners()[0].Owner != owner || image.Owners()[0].Kind != ReadableOwner || !image.Blocks()[2].IncompleteErase {
		t.Fatalf("real replay/capture was not retained: owners=%+v blocks=%+v", image.Owners(), image.Blocks())
	}
}

func TestQualifyImageAtMaximumSupportedExtent(t *testing.T) {
	sharedErasedPage := bytesOf(65_536, 0xff)
	blocks := make([]nandblockerasecuts.Block, 128)
	for block := range blocks {
		blocks[block].Pages = []nandblockerasecuts.Page{{Bytes: sharedErasedPage}}
	}
	media := ftlnandrelocation.MediaObservation{
		LogicalPages: 64, PagesPerBlock: 1, PageBytes: 65_536,
		MaxCompletedErases: modelMaxSafeCompletedErases, Blocks: blocks,
	}
	layout, err := ftlmetadatalayout.New(128, 1, []int64{127})
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(128, 1)
	if err != nil {
		t.Fatal(err)
	}
	image, err := QualifyImage(media, layout, profile, nil)
	if err != nil || len(image.Blocks()) != 128 || len(image.Blocks()[127].Pages) != 1 {
		t.Fatalf("max extent refusal/result=%+v/%v", image, err)
	}
}

func TestSmallImageRoleModelAndOwnerPermutations(t *testing.T) {
	pageKinds := []struct {
		data       byte
		programmed bool
	}{
		{0xff, false}, {0xff, true}, {0x00, true},
	}
	for encoded := 0; encoded < 81; encoded++ {
		value := encoded
		media := ftlnandrelocation.MediaObservation{LogicalPages: 2, PagesPerBlock: 2, PageBytes: 1, MaxCompletedErases: 1, Blocks: make([]nandblockerasecuts.Block, 2)}
		for block := range media.Blocks {
			media.Blocks[block].Pages = make([]nandblockerasecuts.Page, 2)
			for page := range media.Blocks[block].Pages {
				kind := pageKinds[value%len(pageKinds)]
				value /= len(pageKinds)
				media.Blocks[block].Pages[page] = nandblockerasecuts.Page{Bytes: []byte{kind.data}, Programmed: kind.programmed}
			}
		}
		layout, _ := ftlmetadatalayout.New(2, 2, []int64{1})
		for unavailable := 0; unavailable < 2; unavailable++ {
			profile, _ := nandinservicereadfaults.New(2, 2)
			if unavailable == 1 {
				profile, _ = profile.MarkUnavailable(0)
			}
			var candidates []ftlmappingreplayowners.Owner
			for physical := int64(0); physical < 2; physical++ {
				if media.Blocks[0].Pages[physical].Programmed {
					candidates = append(candidates,
						ftlmappingreplayowners.Owner{Logical: int64(len(candidates)), Physical: physical, PublicationSequence: uint64(len(candidates) + 1)})
				}
			}
			for _, owners := range [][]ftlmappingreplayowners.Owner{nil, candidates} {
				image, err := QualifyImage(media, layout, profile, owners)
				if err != nil {
					t.Fatalf("encoded=%d unavailable=%d owners=%v: %v", encoded, unavailable, owners, err)
				}
				ownerKinds := make(map[int64]PageRoleKind)
				for _, owner := range owners {
					kind := ReadableOwnedPage
					if unavailable != 0 {
						kind = UnreadableOwnedPage
					}
					ownerKinds[owner.Physical] = kind
				}
				actual := image.Blocks()
				for physical := 0; physical < 4; physical++ {
					block, page := physical/2, physical%2
					wantRole := MetadataPage
					if block == 0 {
						if kind, owned := ownerKinds[int64(physical)]; owned {
							wantRole = kind
						} else if media.Blocks[block].Pages[page].Programmed {
							wantRole = ProgrammedUnownedPage
						} else {
							wantRole = ErasedUnownedPage
						}
					}
					got := actual[block].Pages[page]
					if got.Role != wantRole || got.PermanentlyUnavailable != (block == 0 && unavailable == 1) ||
						got.IncompleteErase != media.Blocks[block].IncompleteErase {
						t.Fatalf("encoded=%d unavailable=%d physical=%d role=%+v want=%v", encoded, unavailable, physical, got, wantRole)
					}
				}
			}
			if len(candidates) == 2 {
				reversed := []ftlmappingreplayowners.Owner{candidates[1], candidates[0]}
				if image, err := QualifyImage(media, layout, profile, reversed); !errors.Is(err, ErrLogicalOwnerOrder) || !reflect.DeepEqual(image, Image{}) {
					t.Fatalf("encoded=%d reversed owners=%v/%v", encoded, image, err)
				}
			}
		}
	}
}

func FuzzImageAdmission(f *testing.F) {
	f.Add(uint8(0), uint8(0), uint8(0), uint8(0))
	f.Add(uint8(0xff), uint8(1), uint8(0x55), uint8(1))
	f.Fuzz(func(t *testing.T, first, second, third, flags uint8) {
		var media ftlnandrelocation.MediaObservation
		var layout ftlmetadatalayout.Layout
		var profile nandinservicereadfaults.Profile
		var owners []ftlmappingreplayowners.Owner
		media.LogicalPages = 1
		media.PagesPerBlock = 2
		media.PageBytes = 1
		media.Blocks = []nandblockerasecuts.Block{
			{Pages: []nandblockerasecuts.Page{{Bytes: []byte{first}, Programmed: flags&1 != 0}, {Bytes: []byte{second}, Programmed: flags&2 != 0}}},
			{Pages: []nandblockerasecuts.Page{{Bytes: []byte{third}, Programmed: flags&4 != 0}, {Bytes: []byte{0xff}}}},
			{Pages: []nandblockerasecuts.Page{{Bytes: []byte{0xff}}, {Bytes: []byte{0xff}}}},
			{Pages: []nandblockerasecuts.Page{{Bytes: []byte{0xff}}, {Bytes: []byte{0xff}}}},
		}
		media.MaxCompletedErases = 1
		layout, _ = ftlmetadatalayout.New(4, 2, []int64{0})
		profile, _ = nandinservicereadfaults.New(4, 2)
		owners = nil
		image, err := QualifyImage(media, layout, profile, owners)
		valid := true
		for _, block := range media.Blocks {
			for _, page := range block.Pages {
				if !page.Programmed && !referenceErased(page.Bytes) {
					valid = false
				}
			}
		}
		if valid && err != nil {
			t.Fatalf("valid generated image refused: %v", err)
		}
		if !valid && !errors.Is(err, ErrMalformedPhysicalEvidence) {
			t.Fatalf("bad generated media error=%v", err)
		}
		if valid && (len(image.Blocks()) != 4 || len(image.Blocks()[0].Pages) != 2) {
			t.Fatal("accepted image omitted page roles")
		}
	})
}

func referenceErased(data []byte) bool {
	for _, value := range data {
		if value != 0xff {
			return false
		}
	}
	return true
}

func TestImageErrorMessagesRetainCoordinates(t *testing.T) {
	media, layout, profile, _ := imageEvidence()
	media.Blocks[1].Pages[0].Bytes = []byte{0}
	_, err := QualifyImage(media, layout, profile, nil)
	if !errors.Is(err, ErrMalformedPhysicalEvidence) || err == nil || !strings.Contains(err.Error(), "block 1 page 0") {
		t.Fatalf("expected first physical row coordinates, got %v", err)
	}
}
