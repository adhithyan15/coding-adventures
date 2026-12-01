package ftlmetadatarecordreader_test

import (
	"bytes"
	"math/rand"
	"reflect"
	"testing"

	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const metadataPageSize = ftlmappingrecord.FrameSize + 1

func mappingRecord() ftlmappingrecord.Record {
	return ftlmappingrecord.Record{
		Kind: ftlmappingrecord.Publish, Sequence: 9, Logical: 2, Physical: 5,
		CompletedErases: 5,
	}
}

func intentRecord() ftleraseroleevidence.RetainedIntent {
	return ftleraseroleevidence.RetainedIntent{
		Sequence: 17, Block: 3, CompletedErases: 4,
		Stale: []bool{true, false, true, false, false},
	}
}

func familyPayload(t *testing.T, family ftlmetadatarecordslot.Family) [metadataPageSize]byte {
	t.Helper()
	var payload [metadataPageSize]byte
	switch family {
	case ftlmetadatarecordslot.Mapping:
		frame, err := ftlmappingrecord.Encode(mappingRecord())
		if err != nil {
			t.Fatal(err)
		}
		copy(payload[:], frame[:])
	case ftlmetadatarecordslot.EraseIntent:
		frame, err := ftleraseintentrecord.Encode(intentRecord())
		if err != nil {
			t.Fatal(err)
		}
		copy(payload[:], frame[:])
	default:
		t.Fatalf("unsupported sample family %d", family)
	}
	payload[metadataPageSize-1] = 0
	return payload
}

func freshProfile(t *testing.T, blocks, width int) nandinservicereadfaults.Profile {
	t.Helper()
	profile, err := nandinservicereadfaults.New(blocks, width)
	if err != nil {
		t.Fatal(err)
	}
	return profile
}

func erasedPage() nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, metadataPageSize)}
}

func makeBlock(width int, completed uint64) nandblockerasecuts.Block {
	block := nandblockerasecuts.Block{Pages: make([]nandblockerasecuts.Page, width), CompletedErases: completed}
	for index := range block.Pages {
		block.Pages[index] = nandblockerasecuts.Page{Bytes: bytes.Repeat([]byte{0xff}, metadataPageSize)}
	}
	return block
}

func TestBothRecordFamiliesAtEveryProgramCut(t *testing.T) {
	profile := freshProfile(t, 1, 2)
	for _, family := range []ftlmetadatarecordslot.Family{
		ftlmetadatarecordslot.Mapping,
		ftlmetadatarecordslot.EraseIntent,
	} {
		payload := familyPayload(t, family)
		cuts := []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}}
		for prefix := 0; prefix <= ftlmappingrecord.FrameSize; prefix++ {
			cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
		}
		cuts = append(cuts,
			nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia},
			nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete},
		)
		for _, cut := range cuts {
			outcome, err := nandpageprogramcuts.Apply(metadataPageSize, erasedPage(), payload[:], cut)
			if err != nil {
				t.Fatalf("family=%d cut=%+v Apply: %v", family, cut, err)
			}
			block := makeBlock(2, 37)
			block.Pages[1] = nandblockerasecuts.Page{
				Bytes: append([]byte(nil), outcome.State.Bytes...), Programmed: outcome.State.Programmed,
			}
			got, err := ftlmetadatarecordreader.ObserveSlot(block, profile, 0, 1)
			if err != nil {
				t.Fatalf("family=%d cut=%+v ObserveSlot: %v", family, cut, err)
			}
			wantState := ftlmappingrecordpage.Spent
			if cut.Kind == nandpageprogramcuts.BeforeAccept {
				wantState = ftlmappingrecordpage.Erased
			} else if cut.Kind == nandpageprogramcuts.AfterMedia || cut.Kind == nandpageprogramcuts.Complete {
				wantState = ftlmappingrecordpage.Committed
			}
			if got.Block != 0 || got.Page != 1 || got.CompletedErases != 37 || got.Slot.State != wantState {
				t.Fatalf("family=%d cut=%+v observation=%+v", family, cut, got)
			}
			if wantState != ftlmappingrecordpage.Committed {
				if got.Slot.Family != ftlmetadatarecordslot.NoRecord || !zeroSlotRecords(got.Slot) {
					t.Fatalf("uncommitted family=%d cut=%+v exposed data: %+v", family, cut, got)
				}
				continue
			}
			if got.Slot.Family != family {
				t.Fatalf("cut=%+v selected family=%d; want %d", cut, got.Slot.Family, family)
			}
			if family == ftlmetadatarecordslot.Mapping {
				if got.Slot.Mapping != mappingRecord() || !zeroIntent(got.Slot.EraseIntent) {
					t.Fatalf("mapping decode=%+v", got)
				}
			} else if !reflect.DeepEqual(got.Slot.EraseIntent, intentRecord()) || got.Slot.Mapping != (ftlmappingrecord.Record{}) {
				t.Fatalf("erase-intent decode=%+v", got)
			}
			if want := modelObserve(block, profile, 0, 1); !sameObservation(got, want.observation) || want.err != nil {
				t.Fatalf("cut=%+v observation differs from model: got=%+v want=%+v err=%v", cut, got, want.observation, want.err)
			}
		}
	}
}

func TestPhysicalAndEncodedGenerationsRemainSeparate(t *testing.T) {
	profile := freshProfile(t, 1, 2)
	for _, family := range []ftlmetadatarecordslot.Family{ftlmetadatarecordslot.Mapping, ftlmetadatarecordslot.EraseIntent} {
		payload := familyPayload(t, family)
		outcome, err := nandpageprogramcuts.Apply(metadataPageSize, erasedPage(), payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
		block := makeBlock(2, 37)
		block.Pages[0] = nandblockerasecuts.Page{Bytes: outcome.State.Bytes, Programmed: true}
		got, err := ftlmetadatarecordreader.ObserveSlot(block, profile, 0, 0)
		if err != nil {
			t.Fatal(err)
		}
		if got.CompletedErases != 37 {
			t.Fatalf("outer physical generation=%d; want 37", got.CompletedErases)
		}
		switch family {
		case ftlmetadatarecordslot.Mapping:
			if got.Slot.Mapping.CompletedErases != 5 {
				t.Fatalf("mapping record generation=%d; want 5", got.Slot.Mapping.CompletedErases)
			}
		case ftlmetadatarecordslot.EraseIntent:
			if got.Slot.EraseIntent.CompletedErases != 4 {
				t.Fatalf("erase-intent record generation=%d; want 4", got.Slot.EraseIntent.CompletedErases)
			}
		}
	}
}

func TestReadRefusalsReturnZeroAndPreserveErrorIdentity(t *testing.T) {
	profile := freshProfile(t, 2, 2)
	unavailable, err := profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	valid := familyPayload(t, ftlmetadatarecordslot.Mapping)
	validBlock := makeBlock(2, 37)
	validBlock.Pages[0] = nandblockerasecuts.Page{Bytes: append([]byte(nil), valid[:]...), Programmed: true}
	badShape := makeBlock(1, 37)
	overCount := makeBlock(2, ftlmappingrecord.MaxCompletedErases+1)
	incomplete := makeBlock(2, 37)
	incomplete.IncompleteErase = true
	badPageWidth := makeBlock(2, 37)
	badPageWidth.Pages[0] = nandblockerasecuts.Page{Bytes: []byte{0}, Programmed: true}
	badMarker := makeBlock(2, 37)
	badMarker.Pages[0] = nandblockerasecuts.Page{Bytes: bytes.Repeat([]byte{0}, metadataPageSize), Programmed: true}
	badMarker.Pages[0].Bytes[metadataPageSize-1] = 0x7f
	badChecksum := makeBlock(2, 37)
	badChecksum.Pages[0] = nandblockerasecuts.Page{Bytes: append([]byte(nil), valid[:]...), Programmed: true}
	badChecksum.Pages[0].Bytes[12] ^= 1
	unknownMagic := makeBlock(2, 37)
	unknownMagic.Pages[0] = nandblockerasecuts.Page{Bytes: bytes.Repeat([]byte{0}, metadataPageSize), Programmed: true}
	copy(unknownMagic.Pages[0].Bytes, "NOPE")

	for _, test := range []struct {
		name    string
		block   nandblockerasecuts.Block
		profile nandinservicereadfaults.Profile
		index   int64
		page    int64
		want    error
	}{
		{"unconfigured precedes coordinates", validBlock, nandinservicereadfaults.Profile{}, -1, -1, nandinservicereadfaults.ErrUnconfigured},
		{"block bounds", validBlock, profile, -1, -1, nandinservicereadfaults.ErrBlock},
		{"page bounds", validBlock, profile, 0, -1, nandinservicereadfaults.ErrPage},
		{"read fault precedes malformed data", badPageWidth, unavailable, 0, 0, nandinservicereadfaults.ErrBlockUnavailable},
		{"block width", badShape, profile, 0, 0, ftlmetadataslotreader.ErrGeometryMismatch},
		{"erase generation", overCount, profile, 0, 0, nandblockerasecuts.ErrInvalidEraseCount},
		{"incomplete erase", incomplete, profile, 0, 0, ftlmetadataslotreader.ErrIncompleteErase},
		{"selected page width", badPageWidth, profile, 0, 0, nandpageprogramcuts.ErrInvalidPageState},
		{"commit marker", badMarker, profile, 0, 0, ftlmappingrecordpage.ErrCommitMarker},
		{"mapping checksum", badChecksum, profile, 0, 0, ftlmappingrecord.ErrChecksum},
		{"unknown family", unknownMagic, profile, 0, 0, ftlmetadatarecordslot.ErrUnknownFamily},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, gotErr := ftlmetadatarecordreader.ObserveSlot(test.block, test.profile, test.index, test.page)
			if gotErr != test.want || !reflect.DeepEqual(got, ftlmetadatarecordreader.Observation{}) {
				t.Fatalf("observation=%+v err=%v; want zero/%v", got, gotErr, test.want)
			}
		})
	}
}

func TestUnreadableValidRecordDoesNotEscape(t *testing.T) {
	profile := freshProfile(t, 1, 1)
	profile, err := profile.MarkUnavailable(0)
	if err != nil {
		t.Fatal(err)
	}
	payload := familyPayload(t, ftlmetadatarecordslot.Mapping)
	block := makeBlock(1, 37)
	block.Pages[0] = nandblockerasecuts.Page{Bytes: append([]byte(nil), payload[:]...), Programmed: true}
	got, err := ftlmetadatarecordreader.ObserveSlot(block, profile, 0, 0)
	if err != nandinservicereadfaults.ErrBlockUnavailable || !reflect.DeepEqual(got, ftlmetadatarecordreader.Observation{}) {
		t.Fatalf("protected read was skipped or leaked record: observation=%+v err=%v", got, err)
	}
}

func TestUnselectedMalformedSiblingIsNotRead(t *testing.T) {
	profile := freshProfile(t, 1, 2)
	block := makeBlock(2, 8)
	block.Pages[1] = nandblockerasecuts.Page{Bytes: []byte{0}, Programmed: true}
	got, err := ftlmetadatarecordreader.ObserveSlot(block, profile, 0, 0)
	if err != nil || got.Block != 0 || got.Page != 0 || got.CompletedErases != 8 || got.Slot.State != ftlmappingrecordpage.Erased {
		t.Fatalf("valid selected sibling=%+v/%v", got, err)
	}
	if got, err := ftlmetadatarecordreader.ObserveSlot(block, profile, 0, 1); err != nandpageprogramcuts.ErrInvalidPageState || !reflect.DeepEqual(got, ftlmetadatarecordreader.Observation{}) {
		t.Fatalf("selected malformed sibling=%+v/%v", got, err)
	}
}

func TestEraseIntentMaskRemainsDetachedThroughComposition(t *testing.T) {
	profile := freshProfile(t, 1, 1)
	payload := familyPayload(t, ftlmetadatarecordslot.EraseIntent)
	block := makeBlock(1, 37)
	block.Pages[0] = nandblockerasecuts.Page{Bytes: append([]byte(nil), payload[:]...), Programmed: true}
	before := append([]byte(nil), block.Pages[0].Bytes...)
	got, err := ftlmetadatarecordreader.ObserveSlot(block, profile, 0, 0)
	if err != nil || got.Slot.Family != ftlmetadatarecordslot.EraseIntent {
		t.Fatalf("mixed read=%+v/%v", got, err)
	}
	wantStale := append([]bool(nil), got.Slot.EraseIntent.Stale...)
	block.Pages[0].Bytes[32] ^= 0xff
	if !reflect.DeepEqual(got.Slot.EraseIntent.Stale, wantStale) {
		t.Fatalf("input mutation changed returned stale mask: %v", got.Slot.EraseIntent.Stale)
	}
	got.Slot.EraseIntent.Stale[0] = false
	if !bytes.Equal(block.Pages[0].Bytes[:], func() []byte {
		copy := append([]byte(nil), before...)
		copy[32] ^= 0xff
		return copy
	}()) {
		t.Fatal("observation mutation reached the input page")
	}
}

func TestSeededPhysicalAndFrameOracle(t *testing.T) {
	const seed int64 = 0xDB05E3B3
	random := rand.New(rand.NewSource(seed))
	accepted, refused := 0, 0
	for index := 0; index < 2_000; index++ {
		width := 1 + random.Intn(4)
		profile := freshProfile(t, 2, width)
		if random.Intn(5) == 0 {
			profile, _ = profile.MarkUnavailable(random.Intn(2))
		}
		block := makeBlock(width, uint64(random.Intn(64)))
		for pageIndex := range block.Pages {
			switch random.Intn(6) {
			case 0:
				payload := familyPayload(t, ftlmetadatarecordslot.Mapping)
				outcome, _ := nandpageprogramcuts.Apply(metadataPageSize, erasedPage(), payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
				block.Pages[pageIndex] = nandblockerasecuts.Page{Bytes: outcome.State.Bytes, Programmed: true}
			case 1:
				payload := familyPayload(t, ftlmetadatarecordslot.EraseIntent)
				outcome, _ := nandpageprogramcuts.Apply(metadataPageSize, erasedPage(), payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
				block.Pages[pageIndex] = nandblockerasecuts.Page{Bytes: outcome.State.Bytes, Programmed: true}
			case 2:
				block.Pages[pageIndex].Programmed = true
				block.Pages[pageIndex].Bytes[metadataPageSize-1] = 0x7f
			case 3:
				block.Pages[pageIndex] = nandblockerasecuts.Page{Bytes: []byte{0}, Programmed: true}
			}
		}
		if random.Intn(7) == 0 {
			block.IncompleteErase = true
		}
		blockIndex := int64(random.Intn(2))
		pageIndex := int64(random.Intn(width))
		if random.Intn(6) == 0 {
			blockIndex = int64(random.Intn(5) - 2)
		}
		if random.Intn(6) == 0 {
			pageIndex = int64(random.Intn(width+4) - 2)
		}
		result := modelObserve(block, profile, blockIndex, pageIndex)
		compare(t, block, profile, blockIndex, pageIndex, result)
		if result.err == nil {
			accepted++
		} else {
			refused++
		}
	}
	if accepted == 0 || refused == 0 {
		t.Fatalf("seeded observations accepted=%d refused=%d", accepted, refused)
	}
	t.Logf("seed 0x%x checked 2000 observations (%d accepted, %d refusals)", seed, accepted, refused)
}

func FuzzObserveMixedSlot(f *testing.F) {
	for _, family := range []ftlmetadatarecordslot.Family{ftlmetadatarecordslot.Mapping, ftlmetadatarecordslot.EraseIntent} {
		payload := familyPayloadForFuzz(family)
		f.Add(payload[:], true, int64(0), int64(0))
		spent := append([]byte(nil), payload[:]...)
		spent[metadataPageSize-1] = 0xff
		f.Add(spent, true, int64(0), int64(0))
	}
	f.Add(bytes.Repeat([]byte{0xff}, metadataPageSize), false, int64(0), int64(0))
	f.Fuzz(func(t *testing.T, raw []byte, programmed bool, blockIndex, pageIndex int64) {
		if len(raw) > 1_024 {
			t.Skip()
		}
		profile := freshProfile(t, 1, 1)
		block := makeBlock(1, 11)
		block.Pages[0] = nandblockerasecuts.Page{Bytes: append([]byte(nil), raw...), Programmed: programmed}
		expected := modelObserve(block, profile, blockIndex, pageIndex)
		compare(t, block, profile, blockIndex, pageIndex, expected)
	})
}

func familyPayloadForFuzz(family ftlmetadatarecordslot.Family) []byte {
	var payload [metadataPageSize]byte
	switch family {
	case ftlmetadatarecordslot.Mapping:
		frame, _ := ftlmappingrecord.Encode(mappingRecord())
		copy(payload[:], frame[:])
	case ftlmetadatarecordslot.EraseIntent:
		frame, _ := ftleraseintentrecord.Encode(intentRecord())
		copy(payload[:], frame[:])
	}
	payload[metadataPageSize-1] = 0
	return append([]byte(nil), payload[:]...)
}

type modelResult struct {
	observation ftlmetadatarecordreader.Observation
	err         error
}

func modelObserve(block nandblockerasecuts.Block, profile nandinservicereadfaults.Profile, blockIndex, pageIndex int64) modelResult {
	blockCount, width := profile.Geometry()
	if blockCount == 0 || width == 0 {
		return modelResult{err: nandinservicereadfaults.ErrUnconfigured}
	}
	if blockIndex < 0 || blockIndex >= int64(blockCount) {
		return modelResult{err: nandinservicereadfaults.ErrBlock}
	}
	if pageIndex < 0 || pageIndex >= int64(width) {
		return modelResult{err: nandinservicereadfaults.ErrPage}
	}
	for _, unavailable := range profile.UnavailableBlocks() {
		if int64(unavailable) == blockIndex {
			return modelResult{err: nandinservicereadfaults.ErrBlockUnavailable}
		}
	}
	if len(block.Pages) != width {
		return modelResult{err: ftlmetadataslotreader.ErrGeometryMismatch}
	}
	if block.CompletedErases > ftlmappingrecord.MaxCompletedErases {
		return modelResult{err: nandblockerasecuts.ErrInvalidEraseCount}
	}
	if block.IncompleteErase {
		return modelResult{err: ftlmetadataslotreader.ErrIncompleteErase}
	}
	page := block.Pages[int(pageIndex)]
	if len(page.Bytes) != metadataPageSize || (!page.Programmed && !allErased(page.Bytes)) {
		return modelResult{err: nandpageprogramcuts.ErrInvalidPageState}
	}
	slot := ftlmetadatarecordslot.Observation{}
	if !page.Programmed {
		slot.State = ftlmappingrecordpage.Erased
	} else if page.Bytes[metadataPageSize-1] == 0xff {
		slot.State = ftlmappingrecordpage.Spent
	} else if page.Bytes[metadataPageSize-1] != 0 {
		return modelResult{err: ftlmappingrecordpage.ErrCommitMarker}
	} else {
		frame := page.Bytes[:ftlmappingrecord.FrameSize]
		switch string(frame[:4]) {
		case "FTLM":
			record, err := ftlmappingrecord.Decode(frame)
			if err != nil {
				return modelResult{err: err}
			}
			slot.State = ftlmappingrecordpage.Committed
			slot.Family = ftlmetadatarecordslot.Mapping
			slot.Mapping = record
		case "FTLE":
			intent, err := ftleraseintentrecord.Decode(frame)
			if err != nil {
				return modelResult{err: err}
			}
			slot.State = ftlmappingrecordpage.Committed
			slot.Family = ftlmetadatarecordslot.EraseIntent
			slot.EraseIntent = intent
		default:
			return modelResult{err: ftlmetadatarecordslot.ErrUnknownFamily}
		}
	}
	return modelResult{observation: ftlmetadatarecordreader.Observation{
		Block: blockIndex, Page: pageIndex, CompletedErases: block.CompletedErases, Slot: slot,
	}}
}

func compare(t *testing.T, block nandblockerasecuts.Block, profile nandinservicereadfaults.Profile, blockIndex, pageIndex int64, want modelResult) {
	t.Helper()
	got, err := ftlmetadatarecordreader.ObserveSlot(block, profile, blockIndex, pageIndex)
	if !sameError(err, want.err) || !sameObservation(got, want.observation) {
		t.Fatalf("ObserveSlot(%d,%d)=%+v/%v; model=%+v/%v", blockIndex, pageIndex, got, err, want.observation, want.err)
	}
}

func sameObservation(a, b ftlmetadatarecordreader.Observation) bool {
	return a.Block == b.Block && a.Page == b.Page && a.CompletedErases == b.CompletedErases &&
		a.Slot.State == b.Slot.State && a.Slot.Family == b.Slot.Family &&
		a.Slot.Mapping == b.Slot.Mapping && reflect.DeepEqual(a.Slot.EraseIntent, b.Slot.EraseIntent)
}

func zeroSlotRecords(slot ftlmetadatarecordslot.Observation) bool {
	return slot.Mapping == (ftlmappingrecord.Record{}) && zeroIntent(slot.EraseIntent)
}

func zeroIntent(intent ftleraseroleevidence.RetainedIntent) bool {
	return intent.Sequence == 0 && intent.Block == 0 && intent.CompletedErases == 0 && len(intent.Stale) == 0
}

func allErased(raw []byte) bool {
	for _, value := range raw {
		if value != 0xff {
			return false
		}
	}
	return true
}

func sameError(got, want error) bool {
	return got == want
}
