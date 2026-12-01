package ftleraseintentselector

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	ftleraseintentset "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-set"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	ftlprotectederaseintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestBindWindowUsesCurrentIncompleteBlocksInPhysicalOrder(t *testing.T) {
	geometry := ftleraseroleevidence.Geometry{BlockCount: 3, PagesPerBlock: 2, MaxCompletedErases: 5}
	blocks := []nandblockerasecuts.Block{
		incompleteBlock(0),
		completeBlock(1),
		incompleteBlock(1),
	}
	blockZero := bindIntentObservation(8, 0, 0, []bool{true, true}, 1, 5)
	blockTwo := bindIntentObservation(7, 2, 1, []bool{true, true}, 0, 3)
	accepted := []ftlmetadatarecordreader.Observation{
		bindMappingObservation(1, 0, 0, 0, 0),
		bindIntentObservation(4, 2, 0, []bool{true, true}, 0, 1), // historical same-target intent
		blockTwo,
		blockZero,
	}
	before := cloneBindObservations(accepted)
	got, err := BindWindow(geometry, blocks, accepted)
	if err != nil || len(got) != 2 {
		t.Fatalf("bindings=%+v err=%v", got, err)
	}
	if got[0].TargetBlock != 0 || got[0].MetadataBlock != 1 || got[0].MetadataPage != 5 || got[0].Sequence != 8 ||
		got[1].TargetBlock != 2 || got[1].MetadataBlock != 0 || got[1].MetadataPage != 3 || got[1].Sequence != 7 {
		t.Fatalf("bindings lost physical order or metadata provenance: %+v", got)
	}
	for _, binding := range got {
		if !reflect.DeepEqual(binding.Roles, []ftlpagemap.PhysicalStatus{ftlpagemap.Stale, ftlpagemap.Stale}) {
			t.Fatalf("unexpected bound roles: %+v", binding)
		}
	}
	got[0].Roles[0] = ftlpagemap.Free
	if !reflect.DeepEqual(accepted, before) {
		t.Fatal("binding roles or selection mutated the accepted window")
	}
}

func TestBindWindowPreservesGeometryTargetAndFuturePrecedence(t *testing.T) {
	geometry := ftleraseroleevidence.Geometry{BlockCount: 2, PagesPerBlock: 2, MaxCompletedErases: 5}
	blocks := []nandblockerasecuts.Block{incompleteBlock(0), completeBlock(0)}
	if got, err := BindWindow(ftleraseroleevidence.Geometry{}, nil, nil); err != ftleraseroleevidence.ErrInvalidGeometry || got != nil {
		t.Fatalf("geometry precedence got=%v err=%v", got, err)
	}
	badTarget := bindIntentObservation(1, 9, 0, []bool{true, true}, 0, 0)
	if got, err := BindWindow(geometry, blocks[:1], []ftlmetadatarecordreader.Observation{badTarget}); err != ftleraseintentset.ErrBlockCountMismatch || got != nil {
		t.Fatalf("block-count precedence got=%v err=%v", got, err)
	}
	for _, rows := range [][]ftlmetadatarecordreader.Observation{
		{bindIntentObservation(1, 8, 99, []bool{true}, 0, 0), badTarget},
		{badTarget, bindIntentObservation(1, 0, 1, []bool{true, true}, 0, 0)},
	} {
		got, err := BindWindow(geometry, blocks, rows)
		if !errors.Is(err, ErrInvalidTarget) || got != nil {
			t.Fatalf("accepted-order invalid target got=%v err=%v", got, err)
		}
	}
	future := bindIntentObservation(2, 0, 1, []bool{true, true}, 0, 0)
	got, err := BindWindow(geometry, blocks, []ftlmetadatarecordreader.Observation{future})
	if !errors.Is(err, ErrFutureIntentGeneration) || got != nil {
		t.Fatalf("H3D1_WITNESS_FUTURE: future target generation got=%v err=%v", got, err)
	}
}

func TestBindWindowSelectsEveryIncompleteBlockBeforeBinding(t *testing.T) {
	geometry := ftleraseroleevidence.Geometry{BlockCount: 2, PagesPerBlock: 2, MaxCompletedErases: 5}
	blocks := []nandblockerasecuts.Block{incompleteBlock(0), incompleteBlock(0)}
	first := bindIntentObservation(1, 1, 0, []bool{true, true}, 0, 0)
	for _, test := range []struct {
		name string
		rows []ftlmetadatarecordreader.Observation
		want error
	}{
		{name: "lower block missing first", rows: []ftlmetadatarecordreader.Observation{first}, want: ErrMissingIntent},
		{name: "lower block ambiguity first", rows: []ftlmetadatarecordreader.Observation{
			first,
			bindIntentObservation(2, 0, 0, []bool{true, true}, 0, 1),
			bindIntentObservation(3, 0, 0, []bool{true, false}, 0, 2),
		}, want: ErrAmbiguousIntent},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := BindWindow(geometry, blocks, test.rows)
			if !errors.Is(err, test.want) || got != nil {
				t.Fatalf("bindings=%+v err=%v want=%v", got, err, test.want)
			}
		})
	}
	olderBlock := []nandblockerasecuts.Block{incompleteBlock(1), completeBlock(0)}
	older := []ftlmetadatarecordreader.Observation{bindIntentObservation(3, 0, 0, []bool{true, true}, 0, 2)}
	if got, err := BindWindow(geometry, olderBlock, older); err != ErrMissingIntent || got != nil {
		t.Fatalf("H3D1_WITNESS_OLDER: older generation was considered current: bindings=%+v err=%v", got, err)
	}
}

func TestBindWindowDelegatesImageShapeAndRoleChecks(t *testing.T) {
	geometry := ftleraseroleevidence.Geometry{BlockCount: 2, PagesPerBlock: 2, MaxCompletedErases: 5}
	rows := []ftlmetadatarecordreader.Observation{bindIntentObservation(1, 0, 0, []bool{true, true}, 1, 0)}
	badShape := []nandblockerasecuts.Block{incompleteBlock(0), {Pages: []nandblockerasecuts.Page{{Bytes: []byte{0xff}}}}}
	if got, err := BindWindow(geometry, badShape, rows); err != ftleraseintentset.ErrPageCountMismatch || got != nil {
		t.Fatalf("page shape binding=%v err=%v", got, err)
	}
	badCount := []nandblockerasecuts.Block{incompleteBlock(6), completeBlock(0)}
	badCountRows := []ftlmetadatarecordreader.Observation{bindIntentObservation(1, 0, 6, []bool{true, true}, 1, 0)}
	if got, err := BindWindow(geometry, badCount, badCountRows); err != ftleraseroleevidence.ErrInvalidEraseCount || got != nil {
		t.Fatalf("erase count binding=%v err=%v", got, err)
	}
	programmedFree := []nandblockerasecuts.Block{incompleteBlock(0), completeBlock(0)}
	programmedFree[0].Pages[1].Programmed = true
	badIntent := []ftlmetadatarecordreader.Observation{bindIntentObservation(1, 0, 0, []bool{true, false}, 1, 0)}
	if got, err := BindWindow(geometry, programmedFree, badIntent); err != ftleraseroleevidence.ErrProgrammedFreePage || got != nil {
		t.Fatalf("role check binding=%v err=%v", got, err)
	}
}

func TestBindWindowReadsCommittedAndInterruptedPhysicalHistory(t *testing.T) {
	const pageSize = 53
	geometry := ftleraseroleevidence.Geometry{BlockCount: 4, PagesPerBlock: 3, MaxCompletedErases: 5}
	device, err := ftlnandrelocation.NewWithEraseBlocks(1, geometry.BlockCount*geometry.PagesPerBlock, pageSize, geometry.PagesPerBlock, geometry.MaxCompletedErases)
	if err != nil {
		t.Fatal(err)
	}
	payload := bytes.Repeat([]byte{0x5a}, pageSize)
	device, _, err = device.ProgramUnownedPage(0, 1, payload, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	older, err := device.CaptureEraseIntent(0, 1)
	if err != nil {
		t.Fatal(err)
	}
	device = programIntentOnMedia(t, device, 1, older, 0, pageSize)
	device, _, err = device.EraseBlock(0, nandblockerasecuts.Cut{Kind: nandblockerasecuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.ProgramUnownedPage(0, 2, payload, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	current, err := device.CaptureEraseIntent(0, 2)
	if err != nil {
		t.Fatal(err)
	}
	device = programIntentOnMedia(t, device, 1, current, 1, pageSize)
	device, _, err = device.ProgramUnownedPage(2, 0, payload, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.ProgramUnownedPage(2, 2, payload, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	secondTarget, err := device.CaptureEraseIntent(2, 3)
	if err != nil {
		t.Fatal(err)
	}
	device = programIntentOnMedia(t, device, 1, secondTarget, 2, pageSize)
	device, _, err = device.EraseBlock(0, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.EraseBlock(2, nandblockerasecuts.Cut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 2})
	if err != nil {
		t.Fatal(err)
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(int(geometry.BlockCount), int(geometry.PagesPerBlock))
	if err != nil {
		t.Fatal(err)
	}
	accepted := make([]ftlmetadatarecordreader.Observation, 0, 3)
	var cursor ftlmetadatareplayorder.Cursor
	for page := int64(0); page < 3; page++ {
		observation, readErr := ftlmetadatarecordreader.ObserveSlot(media.Blocks[1], profile, 1, page)
		if readErr != nil {
			t.Fatal(readErr)
		}
		next, outcome, admitErr := ftlmetadatareplayorder.Admit(cursor, observation.Slot)
		if admitErr != nil || outcome.Kind != ftlmetadatareplayorder.Accepted {
			t.Fatalf("metadata page %d admission=%+v err=%v", page, outcome, admitErr)
		}
		cursor = next
		accepted = append(accepted, observation)
	}
	if accepted[0].Slot.EraseIntent.CompletedErases != 0 || accepted[1].Slot.EraseIntent.CompletedErases != 1 ||
		accepted[2].Slot.EraseIntent.Block != 2 {
		t.Fatalf("committed history lost its older completed record or target provenance: %+v", accepted)
	}
	got, err := BindWindow(geometry, media.Blocks, accepted)
	if err != nil || len(got) != 2 {
		t.Fatalf("actual media bindings=%+v err=%v", got, err)
	}
	if got[0].TargetBlock != 0 || got[0].TargetCompletedErases != 1 || got[0].MetadataPage != 1 || got[0].Sequence != 2 ||
		!reflect.DeepEqual(got[0].Roles, []ftlpagemap.PhysicalStatus{ftlpagemap.Free, ftlpagemap.Free, ftlpagemap.Stale}) ||
		got[1].TargetBlock != 2 || got[1].TargetCompletedErases != 0 || got[1].MetadataPage != 2 || got[1].Sequence != 3 ||
		!reflect.DeepEqual(got[1].Roles, []ftlpagemap.PhysicalStatus{ftlpagemap.Stale, ftlpagemap.Free, ftlpagemap.Stale}) {
		t.Fatalf("current physical roles/provenance=%+v", got)
	}
}

func TestBindWindowFiniteIndependentModel(t *testing.T) {
	checked := 0
	for blockMask := 0; blockMask < 4; blockMask++ {
		geometry := ftleraseroleevidence.Geometry{BlockCount: 2, PagesPerBlock: 2, MaxCompletedErases: 5}
		blocks := []nandblockerasecuts.Block{completeBlock(0), completeBlock(0)}
		for index := range blocks {
			if blockMask&(1<<index) != 0 {
				blocks[index] = incompleteBlock(0)
			}
		}
		categories := []ftlmetadatarecordreader.Observation{
			bindIntentObservation(1, 0, 0, []bool{true, true}, 4, 3),
			bindIntentObservation(2, 1, 0, []bool{true, true}, 3, 2),
			bindIntentObservation(3, 0, 0, []bool{true, true}, 2, 1),
			bindIntentObservation(4, 0, 1, []bool{true, true}, 1, 0),
			bindIntentObservation(5, -1, 0, []bool{true, true}, 1, 1),
			bindMappingObservation(6, 0, 0, 0, 2),
		}
		for code := 0; code < 6*6*6; code++ {
			value := code
			rows := make([]ftlmetadatarecordreader.Observation, 0, 3)
			for ordinal := 0; ordinal < 3; ordinal++ {
				rows = append(rows, cloneBindObservation(categories[value%6]))
				value /= 6
				if rows[len(rows)-1].Slot.Family == ftlmetadatarecordslot.EraseIntent {
					rows[len(rows)-1].Slot.EraseIntent.Sequence = uint64(ordinal + 1)
				} else {
					rows[len(rows)-1].Slot.Mapping.Sequence = uint64(ordinal + 1)
				}
			}
			want, wantErr := modelBindWindow(geometry, blocks, rows)
			got, gotErr := BindWindow(geometry, blocks, rows)
			if !errors.Is(gotErr, wantErr) || !reflect.DeepEqual(got, want) {
				t.Fatalf("mask=%02b rows=%+v got=%+v/%v model=%+v/%v", blockMask, rows, got, gotErr, want, wantErr)
			}
			checked++
		}
	}
	if checked != 864 {
		t.Fatalf("checked %d cases, want 864", checked)
	}
	t.Logf("independent category model checked %d image/window pairs", checked)
}

func FuzzBindWindowAcceptedWindow(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 4, 5, 6, 7})
	f.Add([]byte{1, 0, 0, 1, 1, 0, 2, 2, 0, 3, 1, 3})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 256 {
			data = data[:256]
		}
		blockCount := int64(2 + byteAt(data, 0)%3)
		geometry := ftleraseroleevidence.Geometry{BlockCount: blockCount, PagesPerBlock: 2, MaxCompletedErases: 5}
		blocks := make([]nandblockerasecuts.Block, blockCount)
		mask := byteAt(data, 1)
		for block := range blocks {
			if mask&(1<<uint(block)) != 0 {
				blocks[block] = incompleteBlock(uint64(byteAt(data, 2+block) % 3))
			} else {
				blocks[block] = completeBlock(uint64(byteAt(data, 2+block) % 3))
			}
		}
		rows := fuzzBindObservations(data[minimum(len(data), 5):])
		want, wantErr := modelBindWindow(geometry, blocks, rows)
		got, gotErr := BindWindow(geometry, blocks, rows)
		if !errors.Is(gotErr, wantErr) || !reflect.DeepEqual(got, want) {
			t.Fatalf("fuzz mismatch geometry=%+v blocks=%+v got=%+v/%v model=%+v/%v", geometry, blocks, got, gotErr, want, wantErr)
		}
	})
}

func modelBindWindow(geometry ftleraseroleevidence.Geometry, blocks []nandblockerasecuts.Block, accepted []ftlmetadatarecordreader.Observation) ([]ftlprotectederaseintent.Binding, error) {
	if geometry.BlockCount < 2 || geometry.PagesPerBlock < 1 || geometry.BlockCount*geometry.PagesPerBlock < 2 {
		return nil, ftleraseroleevidence.ErrInvalidGeometry
	}
	if len(blocks) != int(geometry.BlockCount) {
		return nil, ftleraseintentset.ErrBlockCountMismatch
	}
	for _, record := range accepted {
		if record.Slot.Family != ftlmetadatarecordslot.EraseIntent {
			continue
		}
		intent := record.Slot.EraseIntent
		if intent.Block < 0 || intent.Block >= geometry.BlockCount || intent.CompletedErases > uint64(9_007_199_254_740_991) {
			return nil, ErrInvalidTarget
		}
		if intent.CompletedErases > blocks[int(intent.Block)].CompletedErases {
			return nil, ErrFutureIntentGeneration
		}
	}
	selected := make([]ftleraseintentset.Selection, 0, len(blocks))
	for blockIndex, block := range blocks {
		if !block.IncompleteErase {
			continue
		}
		count := 0
		var match ftlmetadatarecordreader.Observation
		for _, record := range accepted {
			if record.Slot.Family != ftlmetadatarecordslot.EraseIntent {
				continue
			}
			intent := record.Slot.EraseIntent
			if intent.Block == int64(blockIndex) && intent.CompletedErases == block.CompletedErases {
				count++
				if count == 1 {
					match = record
				}
			}
		}
		if count == 0 {
			return nil, ErrMissingIntent
		}
		if count > 1 {
			return nil, ErrAmbiguousIntent
		}
		selected = append(selected, ftleraseintentset.Selection{Block: int64(blockIndex), Sequence: match.Slot.EraseIntent.Sequence, Record: cloneBindObservation(match)})
	}
	for _, block := range blocks {
		if len(block.Pages) != int(geometry.PagesPerBlock) {
			return nil, ftleraseintentset.ErrPageCountMismatch
		}
		if block.CompletedErases > geometry.MaxCompletedErases {
			return nil, ftleraseroleevidence.ErrInvalidEraseCount
		}
	}
	result := make([]ftlprotectederaseintent.Binding, 0, len(selected))
	for _, selection := range selected {
		block := blocks[int(selection.Block)]
		intent := selection.Record.Slot.EraseIntent
		if block.CompletedErases == geometry.MaxCompletedErases {
			return nil, ftleraseroleevidence.ErrEraseBudgetExhausted
		}
		if len(intent.Stale) != len(block.Pages) {
			return nil, ftleraseroleevidence.ErrInvalidEvidenceShape
		}
		if !block.IncompleteErase {
			return nil, ftleraseroleevidence.ErrBlockNotIncomplete
		}
		hasStale := false
		roles := make([]ftlpagemap.PhysicalStatus, len(block.Pages))
		for page, stale := range intent.Stale {
			hasStale = hasStale || stale
			if block.Pages[page].Programmed && !stale {
				return nil, ftleraseroleevidence.ErrProgrammedFreePage
			}
			if stale {
				roles[page] = ftlpagemap.Stale
			} else {
				roles[page] = ftlpagemap.Free
			}
		}
		if !hasStale {
			return nil, ftleraseroleevidence.ErrNoStalePages
		}
		result = append(result, ftlprotectederaseintent.Binding{MetadataBlock: selection.Record.Block, MetadataPage: selection.Record.Page,
			MetadataCompletedErases: selection.Record.CompletedErases, TargetBlock: selection.Block, TargetCompletedErases: block.CompletedErases,
			Sequence: selection.Sequence, Roles: roles})
	}
	return result, nil
}

func incompleteBlock(generation uint64) nandblockerasecuts.Block {
	return nandblockerasecuts.Block{CompletedErases: generation, IncompleteErase: true, Pages: []nandblockerasecuts.Page{
		{Bytes: []byte{0xff}, Programmed: false}, {Bytes: []byte{0}, Programmed: true},
	}}
}

func completeBlock(generation uint64) nandblockerasecuts.Block {
	return nandblockerasecuts.Block{CompletedErases: generation, Pages: []nandblockerasecuts.Page{
		{Bytes: []byte{0xff}, Programmed: false}, {Bytes: []byte{0xff}, Programmed: false},
	}}
}

func bindIntentObservation(sequence uint64, target int64, generation uint64, stale []bool, metadataBlock, metadataPage int64) ftlmetadatarecordreader.Observation {
	return ftlmetadatarecordreader.Observation{Block: metadataBlock, Page: metadataPage, CompletedErases: 77,
		Slot: ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent,
			EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: sequence, Block: target, CompletedErases: generation, Stale: stale}}}
}

func bindMappingObservation(sequence uint64, target int64, generation uint64, metadataBlock, metadataPage int64) ftlmetadatarecordreader.Observation {
	return ftlmetadatarecordreader.Observation{Block: metadataBlock, Page: metadataPage, CompletedErases: generation,
		Slot: ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping,
			Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: sequence, Logical: target, Physical: int64(generation)}}}
}

func cloneBindObservation(observation ftlmetadatarecordreader.Observation) ftlmetadatarecordreader.Observation {
	observation.Slot.EraseIntent.Stale = append([]bool(nil), observation.Slot.EraseIntent.Stale...)
	return observation
}

func cloneBindObservations(observations []ftlmetadatarecordreader.Observation) []ftlmetadatarecordreader.Observation {
	cloned := make([]ftlmetadatarecordreader.Observation, len(observations))
	for index, observation := range observations {
		cloned[index] = cloneBindObservation(observation)
	}
	return cloned
}

func fuzzBindObservations(data []byte) []ftlmetadatarecordreader.Observation {
	if len(data) > 96 {
		data = data[:96]
	}
	rows := make([]ftlmetadatarecordreader.Observation, 0, len(data)/6)
	for offset := 0; offset+5 < len(data); offset += 6 {
		sequence := uint64(len(rows) + 1)
		if data[offset]&1 == 0 {
			rows = append(rows, bindIntentObservation(sequence, int64(int8(data[offset+1])), uint64(data[offset+2]%4), []bool{true, true}, int64(data[offset+3]), int64(data[offset+4])))
		} else {
			rows = append(rows, bindMappingObservation(sequence, int64(data[offset+1]), uint64(data[offset+2]), int64(data[offset+3]), int64(data[offset+4])))
		}
	}
	return rows
}

func byteAt(data []byte, index int) byte {
	if index >= len(data) {
		return 0
	}
	return data[index]
}
func minimum(a, b int) int {
	if a < b {
		return a
	}
	return b
}
