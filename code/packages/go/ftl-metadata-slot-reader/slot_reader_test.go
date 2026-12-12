package ftlmetadataslotreader_test

import (
	"bytes"
	"encoding/binary"
	"errors"
	"math"
	"math/rand"
	"reflect"
	"testing"

	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const metadataPageSize = ftlmappingrecord.FrameSize + 1

func TestObserveSlotValidationPrecedence(t *testing.T) {
	if got, err := ftlmetadataslotreader.ObserveSlot(nandblockerasecuts.Block{}, nandinservicereadfaults.Profile{}, math.MinInt64, math.MaxInt64); !errors.Is(err, nandinservicereadfaults.ErrUnconfigured) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("zero profile precedence: %+v/%v", got, err)
	}
	profile, err := nandinservicereadfaults.New(2, 2)
	if err != nil {
		t.Fatal(err)
	}
	unavailable, err := profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	malformedBlock := nandblockerasecuts.Block{Pages: []nandblockerasecuts.Page{{Bytes: []byte{0}}}}
	for _, test := range []struct {
		name  string
		block int64
		page  int64
		want  error
	}{
		{"block precedes page", -1, -1, nandinservicereadfaults.ErrBlock},
		{"page precedes unavailable", 0, -1, nandinservicereadfaults.ErrPage},
		{"unavailable precedes width", 0, 0, nandinservicereadfaults.ErrBlockUnavailable},
		{"upper block bound", 2, 0, nandinservicereadfaults.ErrBlock},
		{"upper page bound", 1, 2, nandinservicereadfaults.ErrPage},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, gotErr := ftlmetadataslotreader.ObserveSlot(malformedBlock, unavailable, test.block, test.page)
			if !errors.Is(gotErr, test.want) || got != (ftlmetadataslotreader.Observation{}) {
				t.Fatalf("unavailable/bounds observation=%+v error=%v; want zero/%v", got, gotErr, test.want)
			}
		})
	}
	if got, gotErr := ftlmetadataslotreader.ObserveSlot(malformedBlock, profile, 0, 0); !errors.Is(gotErr, ftlmetadataslotreader.ErrGeometryMismatch) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("width mismatch before contents=%+v/%v", got, gotErr)
	}
	validMetadata := erasedBlock(2, 0)
	validMetadata.Pages[0] = pageAsBlock(pageAfter(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 22}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}))
	if got, gotErr := ftlmetadataslotreader.ObserveSlot(validMetadata, unavailable, 0, 0); !errors.Is(gotErr, nandinservicereadfaults.ErrBlockUnavailable) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("unreadable block leaked valid metadata: %+v/%v", got, gotErr)
	}
	wrongWidth := nandblockerasecuts.Block{Pages: make([]nandblockerasecuts.Page, 1), CompletedErases: 1 << 60}
	if got, gotErr := ftlmetadataslotreader.ObserveSlot(wrongWidth, profile, 0, 0); !errors.Is(gotErr, ftlmetadataslotreader.ErrGeometryMismatch) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("geometry must precede erase count: %+v/%v", got, gotErr)
	}
	invalidGeneration := erasedBlock(2, 0)
	invalidGeneration.CompletedErases = ftlmappingrecord.MaxCompletedErases + 1
	invalidGeneration.IncompleteErase = true
	if got, gotErr := ftlmetadataslotreader.ObserveSlot(invalidGeneration, profile, 0, 0); !errors.Is(gotErr, nandblockerasecuts.ErrInvalidEraseCount) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("erase count must precede incomplete flag: %+v/%v", got, gotErr)
	}
	incomplete := erasedBlock(2, 0)
	incomplete.IncompleteErase = true
	incomplete.Pages[0] = nandblockerasecuts.Page{Bytes: []byte{0}, Programmed: true}
	if got, gotErr := ftlmetadataslotreader.ObserveSlot(incomplete, profile, 0, 0); !errors.Is(gotErr, ftlmetadataslotreader.ErrIncompleteErase) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("incomplete flag must precede selected-page shape: %+v/%v", got, gotErr)
	}
}

func TestObserveSlotClassifiesOnlySelectedPage(t *testing.T) {
	profile, err := nandinservicereadfaults.New(4, 3)
	if err != nil {
		t.Fatal(err)
	}
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 9, Logical: 2, Physical: 4, CompletedErases: 7, PriorPublication: 3}
	spent := pageAfter(record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 12})
	committed := pageAfter(record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	block := nandblockerasecuts.Block{Pages: []nandblockerasecuts.Page{
		{Bytes: erasedBytes(), Programmed: false},
		{Bytes: []byte{0}, Programmed: true}, // A malformed sibling is not inspected.
		pageAsBlock(committed),
	}, CompletedErases: 23}
	beforeProfile := profile.UnavailableBlocks()
	cases := []struct {
		page  int64
		state ftlmappingrecordpage.SlotState
		rec   ftlmappingrecord.Record
	}{
		{0, ftlmappingrecordpage.Erased, ftlmappingrecord.Record{}},
		{2, ftlmappingrecordpage.Committed, record},
	}
	block.Pages[1] = pageAsBlock(spent)
	cases = append(cases, struct {
		page  int64
		state ftlmappingrecordpage.SlotState
		rec   ftlmappingrecord.Record
	}{1, ftlmappingrecordpage.Spent, ftlmappingrecord.Record{}})
	beforeBlock := cloneBlock(block)
	for _, test := range cases {
		got, gotErr := ftlmetadataslotreader.ObserveSlot(block, profile, 3, test.page)
		want := ftlmetadataslotreader.Observation{Block: 3, Page: test.page, CompletedErases: 23, State: test.state, Record: test.rec}
		if gotErr != nil || got != want {
			t.Fatalf("page %d observation=%+v/%v; want %+v", test.page, got, gotErr, want)
		}
	}
	if got, gotErr := ftlmetadataslotreader.ObserveSlot(block, profile, 3, 1); gotErr != nil || got.State != ftlmappingrecordpage.Spent {
		t.Fatalf("selected spent sibling=%+v/%v", got, gotErr)
	}
	badSelected := cloneBlock(block)
	badSelected.Pages[1] = nandblockerasecuts.Page{Bytes: []byte{0}, Programmed: true}
	if got, gotErr := ftlmetadataslotreader.ObserveSlot(badSelected, profile, 3, 1); !errors.Is(gotErr, nandpageprogramcuts.ErrInvalidPageState) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("selected malformed page=%+v/%v", got, gotErr)
	}
	badMarker := cloneBlock(block)
	badMarker.Pages[1].Bytes[52] = 0x7f
	if got, gotErr := ftlmetadataslotreader.ObserveSlot(badMarker, profile, 3, 1); !errors.Is(gotErr, ftlmappingrecordpage.ErrCommitMarker) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("selected bad marker=%+v/%v", got, gotErr)
	}
	badCRC := cloneBlock(block)
	badCRC.Pages[1] = pageAsBlock(committed)
	badCRC.Pages[1].Bytes[48] ^= 1
	if got, gotErr := ftlmetadataslotreader.ObserveSlot(badCRC, profile, 3, 1); !errors.Is(gotErr, ftlmappingrecord.ErrChecksum) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("selected bad CRC=%+v/%v", got, gotErr)
	}
	if !reflect.DeepEqual(block, beforeBlock) || !reflect.DeepEqual(profile.UnavailableBlocks(), beforeProfile) {
		t.Fatal("successful or refused observation changed caller values")
	}
}

func TestObserveRawSlotCapturesUntypedBytesAndDetaches(t *testing.T) {
	profile, err := nandinservicereadfaults.New(1, 2)
	if err != nil {
		t.Fatal(err)
	}
	block := erasedBlock(2, 19)
	block.Pages[1] = nandblockerasecuts.Page{
		Bytes: bytes.Repeat([]byte{0x5a}, metadataPageSize), Programmed: true,
	}
	block.Pages[1].Bytes[metadataPageSize-1] = 0x7f // Raw capture does not decode marker values.
	before := cloneBlock(block)
	got, err := ftlmetadataslotreader.ObserveRawSlot(block, profile, 0, 1)
	if err != nil {
		t.Fatal(err)
	}
	want := ftlmetadataslotreader.RawSlot{
		Block: 0, Page: 1, CompletedErases: 19, Programmed: true,
	}
	copy(want.Bytes[:], block.Pages[1].Bytes)
	if got != want {
		t.Fatalf("raw observation=%+v; want %+v", got, want)
	}
	block.Pages[1].Bytes[0] ^= 0xff
	if got.Bytes != want.Bytes {
		t.Fatal("returned raw bytes alias the input block")
	}
	got.Bytes[1] ^= 0xff
	if !reflect.DeepEqual(block, func() nandblockerasecuts.Block {
		copy := cloneBlock(before)
		copy.Pages[1].Bytes[0] ^= 0xff
		return copy
	}()) {
		t.Fatal("mutating raw observation changed caller block")
	}

	// Raw capture preserves width-correct marker/data combinations for later
	// envelope interpretation, including dirty bytes with a clear marker bit.
	block.Pages[1].Programmed = false
	if raw, rawErr := ftlmetadataslotreader.ObserveRawSlot(block, profile, 0, 1); rawErr != nil || raw.Programmed || !bytes.Equal(raw.Bytes[:], block.Pages[1].Bytes) {
		t.Fatalf("raw clear-marker capture=%+v/%v", raw, rawErr)
	}
}

func TestObserveRawSlotPreservesPhysicalRefusalOrder(t *testing.T) {
	if got, err := ftlmetadataslotreader.ObserveRawSlot(nandblockerasecuts.Block{}, nandinservicereadfaults.Profile{}, math.MinInt64, math.MaxInt64); err != nandinservicereadfaults.ErrUnconfigured || got != (ftlmetadataslotreader.RawSlot{}) {
		t.Fatalf("unconfigured raw read=%+v/%v", got, err)
	}
	profile, err := nandinservicereadfaults.New(2, 2)
	if err != nil {
		t.Fatal(err)
	}
	unavailable, err := profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	wrongWidth := nandblockerasecuts.Block{Pages: []nandblockerasecuts.Page{{Bytes: []byte{0}}}, CompletedErases: ftlmappingrecord.MaxCompletedErases + 1}
	for _, test := range []struct {
		profile nandinservicereadfaults.Profile
		block   nandblockerasecuts.Block
		index   int64
		page    int64
		want    error
	}{
		{profile, wrongWidth, -1, -1, nandinservicereadfaults.ErrBlock},
		{profile, wrongWidth, 0, -1, nandinservicereadfaults.ErrPage},
		{unavailable, erasedBlock(2), 0, 0, nandinservicereadfaults.ErrBlockUnavailable},
		{profile, wrongWidth, 0, 0, ftlmetadataslotreader.ErrGeometryMismatch},
		{profile, erasedBlock(2, ftlmappingrecord.MaxCompletedErases+1), 0, 0, nandblockerasecuts.ErrInvalidEraseCount},
		{profile, incompleteMalformedBlock(), 0, 0, ftlmetadataslotreader.ErrIncompleteErase},
		{profile, wrongSelectedPageWidth(), 0, 0, nandpageprogramcuts.ErrInvalidPageState},
	} {
		got, gotErr := ftlmetadataslotreader.ObserveRawSlot(test.block, test.profile, test.index, test.page)
		if gotErr != test.want || got != (ftlmetadataslotreader.RawSlot{}) {
			if test.want == nandinservicereadfaults.ErrBlockUnavailable {
				t.Fatalf("unreadable raw block leaked through protected read: %+v/%v", got, gotErr)
			}
			t.Fatalf("raw refusal (%d,%d)=%+v/%v; want zero/%v", test.index, test.page, got, gotErr, test.want)
		}
	}
}

func incompleteMalformedBlock() nandblockerasecuts.Block {
	block := erasedBlock(2)
	block.IncompleteErase = true
	block.Pages[0] = nandblockerasecuts.Page{Bytes: []byte{0}, Programmed: true}
	return block
}

func wrongSelectedPageWidth() nandblockerasecuts.Block {
	block := erasedBlock(2)
	block.Pages[0] = nandblockerasecuts.Page{Bytes: bytes.Repeat([]byte{0xff}, metadataPageSize-1)}
	return block
}

func TestObserveLostAcknowledgementGenerationAndCoordinateReuse(t *testing.T) {
	profile, err := nandinservicereadfaults.New(1, 2)
	if err != nil {
		t.Fatal(err)
	}
	oldRecord := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 406}
	oldPage := pageAfter(oldRecord, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	block := nandblockerasecuts.Block{Pages: []nandblockerasecuts.Page{pageAsBlock(oldPage), {Bytes: erasedBytes()}}, CompletedErases: 4}
	before := cloneBlock(block)
	erased, err := nandblockerasecuts.Apply(metadataPageSize, 8, block, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil || erased.Acknowledged || erased.Block.CompletedErases != 5 || erased.Block.IncompleteErase {
		t.Fatalf("lost-ack completed erase=%+v/%v", erased, err)
	}
	oldObservation, err := ftlmetadataslotreader.ObserveSlot(block, profile, 0, 0)
	if err != nil || oldObservation.State != ftlmappingrecordpage.Committed || oldObservation.Record != oldRecord || oldObservation.CompletedErases != 4 {
		t.Fatalf("retained old block observation=%+v/%v", oldObservation, err)
	}
	newObservation, err := ftlmetadataslotreader.ObserveSlot(erased.Block, profile, 0, 0)
	if err != nil || newObservation.State != ftlmappingrecordpage.Erased || newObservation.Record != (ftlmappingrecord.Record{}) || newObservation.CompletedErases != 5 {
		t.Fatalf("post-media erased observation=%+v/%v", newObservation, err)
	}
	newRecord := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 407, Logical: 0, Physical: 0, CompletedErases: 5, PriorPublication: 406}
	newPage, err := ftlmappingrecordpage.Program(nandpageprogramcuts.PageState(erased.Block.Pages[0]), newRecord, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	reused := cloneBlock(erased.Block)
	reused.Pages[0] = pageAsBlock(newPage.State)
	reusedObservation, err := ftlmetadataslotreader.ObserveSlot(reused, profile, 0, 0)
	if err != nil || reusedObservation.Block != 0 || reusedObservation.Page != 0 || reusedObservation.CompletedErases != 5 || reusedObservation.State != ftlmappingrecordpage.Committed || reusedObservation.Record != newRecord {
		t.Fatalf("same-coordinate replacement observation=%+v/%v", reusedObservation, err)
	}
	if !reflect.DeepEqual(block, before) || !bytes.Equal(block.Pages[0].Bytes, oldPage.Bytes) {
		t.Fatal("erase or observation changed retained predecessor block")
	}
}

func TestObserveIncompleteEraseHidesValidSuffixMetadata(t *testing.T) {
	profile, err := nandinservicereadfaults.New(1, 3)
	if err != nil {
		t.Fatal(err)
	}
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Lose, Sequence: 12, Logical: 1, Physical: 2, PriorPublication: 11}
	valid := pageAfter(record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	block := nandblockerasecuts.Block{Pages: []nandblockerasecuts.Page{{Bytes: erasedBytes()}, {Bytes: erasedBytes()}, pageAsBlock(valid)}}
	partial, err := nandblockerasecuts.Apply(metadataPageSize, 3, block, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil || !partial.Block.IncompleteErase || partial.Block.CompletedErases != 0 {
		t.Fatalf("partial erase=%+v/%v", partial, err)
	}
	if !partial.Block.Pages[2].Programmed || partial.Block.Pages[2].Bytes[52] != 0 {
		t.Fatal("suffix record lost its still-valid terminal marker witness")
	}
	if got, gotErr := ftlmetadataslotreader.ObserveSlot(partial.Block, profile, 0, 2); !errors.Is(gotErr, ftlmetadataslotreader.ErrIncompleteErase) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("valid suffix leaked from incomplete generation: %+v/%v", got, gotErr)
	}
}

func TestObserveSlotMaximumGeometryAndSignedBounds(t *testing.T) {
	profile, err := nandinservicereadfaults.New(1_024, 256)
	if err != nil {
		t.Fatal(err)
	}
	block := erasedBlock(256, 0)
	got, err := ftlmetadataslotreader.ObserveSlot(block, profile, 1_023, 255)
	if err != nil || got != (ftlmetadataslotreader.Observation{Block: 1_023, Page: 255, State: ftlmappingrecordpage.Erased}) {
		t.Fatalf("maximum bounded coordinates=%+v/%v", got, err)
	}
	block.CompletedErases = ftlmappingrecord.MaxCompletedErases
	got, err = ftlmetadataslotreader.ObserveSlot(block, profile, 1_023, 255)
	if err != nil || got.CompletedErases != ftlmappingrecord.MaxCompletedErases {
		t.Fatalf("maximum supported erase generation=%+v/%v", got, err)
	}
	block.CompletedErases++
	if got, gotErr := ftlmetadataslotreader.ObserveSlot(block, profile, 1_023, 255); !errors.Is(gotErr, nandblockerasecuts.ErrInvalidEraseCount) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("generation above portable maximum=%+v/%v", got, gotErr)
	}
	for _, test := range []struct {
		block, page int64
		want        error
	}{
		{math.MinInt64, 0, nandinservicereadfaults.ErrBlock},
		{math.MaxInt64, 0, nandinservicereadfaults.ErrBlock},
		{0, math.MinInt64, nandinservicereadfaults.ErrPage},
		{0, math.MaxInt64, nandinservicereadfaults.ErrPage},
		{1_024, 0, nandinservicereadfaults.ErrBlock},
		{0, 256, nandinservicereadfaults.ErrPage},
	} {
		if got, gotErr := ftlmetadataslotreader.ObserveSlot(block, profile, test.block, test.page); !errors.Is(gotErr, test.want) || got != (ftlmetadataslotreader.Observation{}) {
			t.Fatalf("signed bounds (%d,%d)=%+v/%v; want zero/%v", test.block, test.page, got, gotErr, test.want)
		}
	}
}

func TestSeededObservationOracle(t *testing.T) {
	const seed int64 = 0xDB05E2B1
	random := rand.New(rand.NewSource(seed))
	accepted, refused := 0, 0
	for index := 0; index < 2_048; index++ {
		blockCount, width := 1+random.Intn(4), 1+random.Intn(8)
		profile, err := nandinservicereadfaults.New(blockCount, width)
		if err != nil {
			t.Fatal(err)
		}
		blockIndex := random.Intn(blockCount)
		if random.Intn(4) == 0 {
			profile, err = profile.MarkUnavailable(blockIndex)
			if err != nil {
				t.Fatal(err)
			}
		}
		block := erasedBlock(width, uint64(random.Intn(32)))
		for page := range block.Pages {
			switch random.Intn(5) {
			case 0:
				block.Pages[page] = pageAsBlock(pageAfter(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: uint64(index + 1), Logical: int64(page), Physical: int64(page)}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: random.Intn(53)}))
			case 1:
				block.Pages[page] = pageAsBlock(pageAfter(ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: uint64(index + 1), Logical: int64(page), Physical: int64(page)}, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}))
			case 2:
				block.Pages[page].Programmed = true
				block.Pages[page].Bytes[52] = 0x7f
			}
		}
		if random.Intn(5) == 0 {
			block.IncompleteErase = true
		}
		selectedBlock, selectedPage := int64(random.Intn(blockCount)), int64(random.Intn(width))
		if random.Intn(5) == 0 {
			selectedBlock = int64(random.Intn(blockCount+3) - 2)
		}
		if random.Intn(5) == 0 {
			selectedPage = int64(random.Intn(width+3) - 2)
		}
		compareObservation(t, block, profile, selectedBlock, selectedPage)
		if modelObserve(block, profile, selectedBlock, selectedPage).err == nil {
			accepted++
		} else {
			refused++
		}
	}
	if accepted == 0 || refused == 0 {
		t.Fatalf("seeded observations accepted=%d refused=%d", accepted, refused)
	}
	t.Logf("seed 0x%x compared 2048 observations: %d accepted, %d typed refusals", seed, accepted, refused)
}

func FuzzObserveSlotRawBlock(f *testing.F) {
	f.Add([]byte{2, 3, 0, 0, 0xff, 1, 0, 0})
	f.Add([]byte{1, 1, 1, 0, 0x7f, 3, 0xff})
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 4_096 {
			t.Skip()
		}
		profile, block, blockIndex, pageIndex := fixtureFromBytes(raw)
		compareObservation(t, block, profile, blockIndex, pageIndex)
	})
}

func FuzzObserveSlotHistory(f *testing.F) {
	f.Add([]byte{1, 2, 0, 1, 2, 3, 4, 5, 6, 7})
	f.Add([]byte{0xff, 0, 1, 0x7f, 0, 0xff})
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 128 {
			t.Skip()
		}
		profile, block, _, _ := fixtureFromBytes(commands)
		for index, command := range commands {
			blockIndex := int64((command >> 1) % uint8(maxInt(1, profileBlockCount(profile))))
			pageIndex := int64(command % uint8(maxInt(1, profilePageWidth(profile))))
			if index%11 == 0 {
				blockIndex = int64(int8(command))
			}
			if index%13 == 0 {
				pageIndex = int64(int8(command))
			}
			compareObservation(t, block, profile, blockIndex, pageIndex)
		}
	})
}

type observationModel struct {
	observation ftlmetadataslotreader.Observation
	err         error
}

func modelObserve(block nandblockerasecuts.Block, profile nandinservicereadfaults.Profile, blockIndex, pageIndex int64) observationModel {
	blockCount, width := profile.Geometry()
	if blockCount == 0 || width == 0 {
		return observationModel{err: nandinservicereadfaults.ErrUnconfigured}
	}
	if blockIndex < 0 || blockIndex >= int64(blockCount) {
		return observationModel{err: nandinservicereadfaults.ErrBlock}
	}
	if pageIndex < 0 || pageIndex >= int64(width) {
		return observationModel{err: nandinservicereadfaults.ErrPage}
	}
	for _, unavailable := range profile.UnavailableBlocks() {
		if int64(unavailable) == blockIndex {
			return observationModel{err: nandinservicereadfaults.ErrBlockUnavailable}
		}
	}
	if len(block.Pages) != width {
		return observationModel{err: ftlmetadataslotreader.ErrGeometryMismatch}
	}
	if block.CompletedErases > ftlmappingrecord.MaxCompletedErases {
		return observationModel{err: nandblockerasecuts.ErrInvalidEraseCount}
	}
	if block.IncompleteErase {
		return observationModel{err: ftlmetadataslotreader.ErrIncompleteErase}
	}
	page := block.Pages[int(pageIndex)]
	if len(page.Bytes) != metadataPageSize || (!page.Programmed && !allFF(page.Bytes)) {
		return observationModel{err: nandpageprogramcuts.ErrInvalidPageState}
	}
	if !page.Programmed {
		return observationModel{observation: ftlmetadataslotreader.Observation{Block: blockIndex, Page: pageIndex, CompletedErases: block.CompletedErases, State: ftlmappingrecordpage.Erased}}
	}
	switch page.Bytes[52] {
	case 0xff:
		return observationModel{observation: ftlmetadataslotreader.Observation{Block: blockIndex, Page: pageIndex, CompletedErases: block.CompletedErases, State: ftlmappingrecordpage.Spent}}
	case 0:
		record, err := ftlmappingrecord.Decode(page.Bytes[:52])
		if err != nil {
			return observationModel{err: err}
		}
		return observationModel{observation: ftlmetadataslotreader.Observation{Block: blockIndex, Page: pageIndex, CompletedErases: block.CompletedErases, State: ftlmappingrecordpage.Committed, Record: record}}
	default:
		return observationModel{err: ftlmappingrecordpage.ErrCommitMarker}
	}
}

func compareObservation(t *testing.T, block nandblockerasecuts.Block, profile nandinservicereadfaults.Profile, blockIndex, pageIndex int64) {
	t.Helper()
	beforeBlock, beforeUnavailable := cloneBlock(block), profile.UnavailableBlocks()
	wantRaw, rawModelErr := modelRawSlot(block, profile, blockIndex, pageIndex)
	gotRaw, rawErr := ftlmetadataslotreader.ObserveRawSlot(block, profile, blockIndex, pageIndex)
	if !sameError(rawErr, rawModelErr) || gotRaw != wantRaw {
		t.Fatalf("ObserveRawSlot(%d,%d)=%+v/%v; model=%+v/%v", blockIndex, pageIndex, gotRaw, rawErr, wantRaw, rawModelErr)
	}
	want := modelObserve(block, profile, blockIndex, pageIndex)
	got, gotErr := ftlmetadataslotreader.ObserveSlot(block, profile, blockIndex, pageIndex)
	if !sameError(gotErr, want.err) || got != want.observation {
		t.Fatalf("ObserveSlot(%d,%d)=%+v/%v; model=%+v/%v", blockIndex, pageIndex, got, gotErr, want.observation, want.err)
	}
	if !reflect.DeepEqual(block, beforeBlock) || !reflect.DeepEqual(profile.UnavailableBlocks(), beforeUnavailable) {
		t.Fatal("ObserveSlot changed caller block or profile")
	}
}

func modelRawSlot(block nandblockerasecuts.Block, profile nandinservicereadfaults.Profile, blockIndex, pageIndex int64) (ftlmetadataslotreader.RawSlot, error) {
	blockCount, width := profile.Geometry()
	if blockCount == 0 || width == 0 {
		return ftlmetadataslotreader.RawSlot{}, nandinservicereadfaults.ErrUnconfigured
	}
	if blockIndex < 0 || blockIndex >= int64(blockCount) {
		return ftlmetadataslotreader.RawSlot{}, nandinservicereadfaults.ErrBlock
	}
	if pageIndex < 0 || pageIndex >= int64(width) {
		return ftlmetadataslotreader.RawSlot{}, nandinservicereadfaults.ErrPage
	}
	for _, unavailable := range profile.UnavailableBlocks() {
		if int64(unavailable) == blockIndex {
			return ftlmetadataslotreader.RawSlot{}, nandinservicereadfaults.ErrBlockUnavailable
		}
	}
	if len(block.Pages) != width {
		return ftlmetadataslotreader.RawSlot{}, ftlmetadataslotreader.ErrGeometryMismatch
	}
	if block.CompletedErases > ftlmappingrecord.MaxCompletedErases {
		return ftlmetadataslotreader.RawSlot{}, nandblockerasecuts.ErrInvalidEraseCount
	}
	if block.IncompleteErase {
		return ftlmetadataslotreader.RawSlot{}, ftlmetadataslotreader.ErrIncompleteErase
	}
	page := block.Pages[int(pageIndex)]
	if len(page.Bytes) != metadataPageSize {
		return ftlmetadataslotreader.RawSlot{}, nandpageprogramcuts.ErrInvalidPageState
	}
	raw := ftlmetadataslotreader.RawSlot{
		Block: blockIndex, Page: pageIndex, CompletedErases: block.CompletedErases,
		Programmed: page.Programmed,
	}
	copy(raw.Bytes[:], page.Bytes)
	return raw, nil
}

func fixtureFromBytes(raw []byte) (nandinservicereadfaults.Profile, nandblockerasecuts.Block, int64, int64) {
	blocks := 1 + int(byteAt(raw, 0))%4
	width := 1 + int(byteAt(raw, 1))%8
	profile, _ := nandinservicereadfaults.New(blocks, width)
	if byteAt(raw, 2)&1 != 0 {
		profile, _ = profile.MarkUnavailable(int(byteAt(raw, 3)) % blocks)
	}
	pageCount := int(byteAt(raw, 4)) % (width + 2)
	block := nandblockerasecuts.Block{Pages: make([]nandblockerasecuts.Page, pageCount), CompletedErases: uint64(byteAt(raw, 5))}
	if byteAt(raw, 6)&1 != 0 {
		block.IncompleteErase = true
	}
	for pageIndex := range block.Pages {
		block.Pages[pageIndex].Bytes = make([]byte, metadataPageSize)
		for offset := range block.Pages[pageIndex].Bytes {
			block.Pages[pageIndex].Bytes[offset] = byteAt(raw, 7+pageIndex*metadataPageSize+offset)
		}
		block.Pages[pageIndex].Programmed = byteAt(raw, 7+pageIndex*metadataPageSize+metadataPageSize-1)&1 != 0
	}
	var blockIndex, pageIndex int64
	if len(raw) >= 24 {
		blockIndex = int64(binary.LittleEndian.Uint64(raw[8:16]))
		pageIndex = int64(binary.LittleEndian.Uint64(raw[16:24]))
	}
	return profile, block, blockIndex, pageIndex
}

func pageAfter(record ftlmappingrecord.Record, cut nandpageprogramcuts.Cut) nandpageprogramcuts.PageState {
	outcome, err := ftlmappingrecordpage.Program(erasedPage(), record, cut)
	if err != nil {
		panic(err)
	}
	return outcome.State
}

func pageAsBlock(page nandpageprogramcuts.PageState) nandblockerasecuts.Page {
	return nandblockerasecuts.Page{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
}

func erasedBlock(width int, generations ...uint64) nandblockerasecuts.Block {
	block := nandblockerasecuts.Block{Pages: make([]nandblockerasecuts.Page, width)}
	if len(generations) > 0 {
		block.CompletedErases = generations[0]
	}
	for index := range block.Pages {
		block.Pages[index] = nandblockerasecuts.Page{Bytes: erasedBytes()}
	}
	return block
}

func erasedPage() nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: erasedBytes()}
}

func erasedBytes() []byte {
	return bytes.Repeat([]byte{0xff}, metadataPageSize)
}

func cloneBlock(block nandblockerasecuts.Block) nandblockerasecuts.Block {
	clone := nandblockerasecuts.Block{CompletedErases: block.CompletedErases, IncompleteErase: block.IncompleteErase, Pages: make([]nandblockerasecuts.Page, len(block.Pages))}
	for index, page := range block.Pages {
		clone.Pages[index] = nandblockerasecuts.Page{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
	}
	return clone
}

func allFF(value []byte) bool {
	for _, item := range value {
		if item != 0xff {
			return false
		}
	}
	return true
}

func sameError(got, want error) bool {
	if want == nil {
		return got == nil
	}
	return errors.Is(got, want)
}

func byteAt(data []byte, index int) byte {
	if len(data) == 0 {
		return 0
	}
	return data[index%len(data)]
}

func profileBlockCount(profile nandinservicereadfaults.Profile) int {
	blocks, _ := profile.Geometry()
	return blocks
}

func profilePageWidth(profile nandinservicereadfaults.Profile) int {
	_, width := profile.Geometry()
	return width
}

func maxInt(left, right int) int {
	if left > right {
		return left
	}
	return right
}
