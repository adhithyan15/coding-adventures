package ftleraseintentset_test

import (
	"math/rand"
	"reflect"
	"testing"

	ftleraseintentset "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-set"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	ftlprotectederaseintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
)

func image(blocks int, pages int, incomplete []bool, counts []uint64, markerMasks []int) []nandblockerasecuts.Block {
	result := make([]nandblockerasecuts.Block, blocks)
	for blockIndex := range result {
		result[blockIndex].Pages = make([]nandblockerasecuts.Page, pages)
		result[blockIndex].CompletedErases = counts[blockIndex]
		result[blockIndex].IncompleteErase = incomplete[blockIndex]
		for pageIndex := 0; pageIndex < pages; pageIndex++ {
			result[blockIndex].Pages[pageIndex].Programmed = markerMasks[blockIndex]&(1<<pageIndex) != 0
		}
	}
	return result
}

func selectedIntent(target int64, sequence uint64, generation uint64, staleMask int, pages int) ftlmetadatarecordreader.Observation {
	stale := make([]bool, pages)
	for page := range stale {
		stale[page] = staleMask&(1<<page) != 0
	}
	return ftlmetadatarecordreader.Observation{
		Block: 17 + target, Page: 5 + target, CompletedErases: 70 + generation,
		Slot: ftlmetadatarecordslot.Observation{
			State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent,
			EraseIntent: ftleraseroleevidence.RetainedIntent{
				Sequence: sequence, Block: target, CompletedErases: generation, Stale: stale,
			},
		},
	}
}

func TestBindSelectedSetSortsTargetsAndPreservesProvenance(t *testing.T) {
	geometry := ftleraseroleevidence.Geometry{BlockCount: 4, PagesPerBlock: 3, MaxCompletedErases: 9}
	blocks := image(4, 3, []bool{true, false, true, false}, []uint64{2, 1, 5, 0}, []int{1, 0, 4, 0})
	selections := []ftleraseintentset.Selection{
		{Block: 2, Sequence: 42, Record: selectedIntent(2, 42, 5, 5, 3)},
		{Block: 0, Sequence: 31, Record: selectedIntent(0, 31, 2, 3, 3)},
	}
	got, err := ftleraseintentset.BindSelectedSet(geometry, blocks, selections)
	if err != nil {
		t.Fatal(err)
	}
	if len(got) != 2 || got[0].TargetBlock != 0 || got[1].TargetBlock != 2 {
		t.Fatalf("bindings are not complete and ascending: %+v", got)
	}
	if got[0].Sequence != 31 || got[1].Sequence != 42 || got[0].MetadataCompletedErases != 72 || got[0].TargetCompletedErases != 2 || got[1].MetadataCompletedErases != 75 || got[1].TargetCompletedErases != 5 {
		t.Fatalf("binding provenance lost or conflated: %+v", got)
	}
	if !reflect.DeepEqual(got[0].Roles, []ftlpagemap.PhysicalStatus{ftlpagemap.Stale, ftlpagemap.Stale, ftlpagemap.Free}) ||
		!reflect.DeepEqual(got[1].Roles, []ftlpagemap.PhysicalStatus{ftlpagemap.Stale, ftlpagemap.Free, ftlpagemap.Stale}) {
		t.Fatalf("unexpected ascending roles: %+v", got)
	}
}

func TestBindSelectedSetEmptyTerminalImage(t *testing.T) {
	geometry := ftleraseroleevidence.Geometry{BlockCount: 2, PagesPerBlock: 1, MaxCompletedErases: 0}
	blocks := image(2, 1, []bool{false, false}, []uint64{0, 0}, []int{0, 0})
	got, err := ftleraseintentset.BindSelectedSet(geometry, blocks, nil)
	if err != nil || got == nil || len(got) != 0 {
		t.Fatalf("empty terminal set = %#v, %v; want nonnil empty result", got, err)
	}
}

func TestBindSelectedSetImageAndSelectionPrecedence(t *testing.T) {
	geometry := ftleraseroleevidence.Geometry{BlockCount: 2, PagesPerBlock: 2, MaxCompletedErases: 3}
	blocks := image(2, 2, []bool{true, false}, []uint64{0, 0}, []int{0, 0})
	wrongWidth := image(2, 1, []bool{true, false}, []uint64{0, 9}, []int{0, 0})
	badGeometry := ftleraseroleevidence.Geometry{}
	tests := []struct {
		name       string
		geometry   ftleraseroleevidence.Geometry
		blocks     []nandblockerasecuts.Block
		selections []ftleraseintentset.Selection
		want       error
	}{
		{"geometry before count", badGeometry, nil, []ftleraseintentset.Selection{{Block: 99}}, ftleraseroleevidence.ErrInvalidGeometry},
		{"block count", geometry, blocks[:1], nil, ftleraseintentset.ErrBlockCountMismatch},
		{"page count before erase count", geometry, wrongWidth, nil, ftleraseintentset.ErrPageCountMismatch},
		{"erase count after page width", geometry, image(2, 2, []bool{true, false}, []uint64{0, 4}, []int{0, 0}), nil, ftleraseroleevidence.ErrInvalidEraseCount},
		{"out of range selection", geometry, blocks, []ftleraseintentset.Selection{{Block: 2}}, ftleraseintentset.ErrSelectionOutOfRange},
		{"completed before duplicate", geometry, blocks, []ftleraseintentset.Selection{{Block: 1}, {Block: 1}}, ftleraseintentset.ErrSelectionForCompletedBlock},
		{"duplicate incomplete selection", geometry, blocks, []ftleraseintentset.Selection{{Block: 0}, {Block: 0}}, ftleraseintentset.ErrDuplicateSelection},
		{"missing lowest target", geometry, image(2, 2, []bool{true, true}, []uint64{0, 0}, []int{0, 0}), nil, ftleraseintentset.ErrMissingSelection},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			got, err := ftleraseintentset.BindSelectedSet(test.geometry, test.blocks, test.selections)
			if err != test.want || got != nil {
				t.Fatalf("BindSelectedSet() = %#v, %v; want nil and %v", got, err, test.want)
			}
		})
	}
}

func TestBindSelectedSetReportsLowestMissingAndNoPartialResult(t *testing.T) {
	geometry := ftleraseroleevidence.Geometry{BlockCount: 3, PagesPerBlock: 2, MaxCompletedErases: 4}
	blocks := image(3, 2, []bool{true, true, false}, []uint64{1, 2, 0}, []int{0, 0, 0})
	got, err := ftleraseintentset.BindSelectedSet(geometry, blocks, nil)
	if err != ftleraseintentset.ErrMissingSelection || got != nil {
		t.Fatalf("missing selection = %#v, %v; want lowest missing error and nil", got, err)
	}

	selections := []ftleraseintentset.Selection{
		{Block: 0, Sequence: 7, Record: selectedIntent(0, 7, 1, 1, 2)},
		{Block: 1, Sequence: 9, Record: selectedIntent(1, 8, 2, 3, 2)},
	}
	got, err = ftleraseintentset.BindSelectedSet(geometry, blocks, selections)
	if err != ftleraseroleevidence.ErrIntentSequenceMismatch || got != nil {
		t.Fatalf("late refusal returned partial result=%#v err=%v", got, err)
	}
}

func TestBindSelectedSetOwnsInputsAndResults(t *testing.T) {
	geometry := ftleraseroleevidence.Geometry{BlockCount: 2, PagesPerBlock: 3, MaxCompletedErases: 4}
	blocks := image(2, 3, []bool{true, true}, []uint64{1, 2}, []int{0, 0})
	selections := []ftleraseintentset.Selection{
		{Block: 0, Sequence: 11, Record: selectedIntent(0, 11, 1, 5, 3)},
		{Block: 1, Sequence: 12, Record: selectedIntent(1, 12, 2, 6, 3)},
	}
	got, err := ftleraseintentset.BindSelectedSet(geometry, blocks, selections)
	if err != nil {
		t.Fatal(err)
	}
	blocks[0].Pages[0].Programmed = true
	selections[0].Record.Slot.EraseIntent.Stale[0] = false
	if got[0].Roles[0] != ftlpagemap.Stale || got[1].Roles[1] != ftlpagemap.Stale {
		t.Fatalf("input changes altered returned roles: %+v", got)
	}
	got[0].Roles[0] = ftlpagemap.Free
	if got[1].Roles[1] != ftlpagemap.Stale || selections[0].Record.Slot.EraseIntent.Stale[0] {
		t.Fatal("result mutation reached another binding or caller input")
	}
}

func TestBindSelectedSetFiniteModelAndSingleTargetParity(t *testing.T) {
	checked, accepted, refused := 0, 0, 0
	for pages := 2; pages <= 4; pages++ {
		for incompleteMask := 0; incompleteMask < 4; incompleteMask++ {
			for target0Markers := 0; target0Markers < 1<<pages; target0Markers++ {
				for target1Markers := 0; target1Markers < 1<<pages; target1Markers++ {
					for target0Stale := 0; target0Stale < 1<<pages; target0Stale++ {
						for target1Stale := 0; target1Stale < 1<<pages; target1Stale++ {
							blocks := image(2, pages, []bool{incompleteMask&1 != 0, incompleteMask&2 != 0}, []uint64{1, 2}, []int{target0Markers, target1Markers})
							selections := []ftleraseintentset.Selection{}
							if incompleteMask&1 != 0 {
								selections = append(selections, ftleraseintentset.Selection{Block: 0, Sequence: 10, Record: selectedIntent(0, 10, 1, target0Stale, pages)})
							}
							if incompleteMask&2 != 0 {
								selections = append(selections, ftleraseintentset.Selection{Block: 1, Sequence: 11, Record: selectedIntent(1, 11, 2, target1Stale, pages)})
							}
							if incompleteMask == 3 {
								selections[0], selections[1] = selections[1], selections[0]
							}
							want, wantErr := modelSet(ftleraseroleevidence.Geometry{BlockCount: 2, PagesPerBlock: int64(pages), MaxCompletedErases: 4}, blocks, selections)
							got, err := ftleraseintentset.BindSelectedSet(ftleraseroleevidence.Geometry{BlockCount: 2, PagesPerBlock: int64(pages), MaxCompletedErases: 4}, blocks, selections)
							if err != wantErr || !sameBindings(got, want) {
								t.Fatalf("pages=%d incomplete=%b markers=%b/%b got=%#v/%v want=%#v/%v", pages, incompleteMask, target0Markers, target1Markers, got, err, want, wantErr)
							}
							if err == nil {
								accepted++
							} else {
								refused++
							}
							checked++
						}
					}
				}
			}
		}
	}
	if checked != 279552 || accepted == 0 || refused == 0 {
		t.Fatalf("checked=%d accepted=%d refused=%d", checked, accepted, refused)
	}
	t.Logf("finite independent set model checked %d cases (%d accepted, %d refused)", checked, accepted, refused)
}

func TestBindSelectedSetSeededHistories(t *testing.T) {
	rng := rand.New(rand.NewSource(0xe3b3b2))
	accepted, refused := 0, 0
	for trial := 0; trial < 6000; trial++ {
		blocksCount := 2 + rng.Intn(5)
		pages := 2 + rng.Intn(7)
		geometry := ftleraseroleevidence.Geometry{BlockCount: int64(blocksCount), PagesPerBlock: int64(pages), MaxCompletedErases: 7}
		incomplete := make([]bool, blocksCount)
		counts := make([]uint64, blocksCount)
		markers := make([]int, blocksCount)
		selections := make([]ftleraseintentset.Selection, 0, blocksCount)
		for block := 0; block < blocksCount; block++ {
			incomplete[block] = rng.Intn(2) == 1
			counts[block] = uint64(rng.Intn(8))
			markers[block] = rng.Intn(1 << pages)
			if incomplete[block] {
				sequence := uint64(1 + rng.Intn(20))
				selections = append(selections, ftleraseintentset.Selection{Block: int64(block), Sequence: sequence,
					Record: selectedIntent(int64(block), sequence, counts[block], rng.Intn(1<<pages), pages)})
			}
		}
		blocks := image(blocksCount, pages, incomplete, counts, markers)
		if len(selections) > 1 && rng.Intn(2) == 0 {
			selections[0], selections[len(selections)-1] = selections[len(selections)-1], selections[0]
		}
		switch rng.Intn(5) {
		case 0:
			if len(selections) > 0 {
				selections = selections[:len(selections)-1]
			}
		case 1:
			selections = append(selections, ftleraseintentset.Selection{Block: int64(blocksCount)})
		case 2:
			if len(selections) > 0 {
				selections[0].Sequence++
			}
		case 3:
			if len(selections) > 0 && pages > 0 {
				selections[0].Record.Slot.EraseIntent.Stale[0] = false
			}
		case 4:
			if len(selections) > 0 {
				selections = append(selections, selections[0])
			}
		}
		want, wantErr := modelSet(geometry, blocks, selections)
		got, err := ftleraseintentset.BindSelectedSet(geometry, blocks, selections)
		if err != wantErr || !sameBindings(got, want) {
			t.Fatalf("trial=%d got=%#v/%v want=%#v/%v", trial, got, err, want, wantErr)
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
	t.Logf("fixed seed checked 6,000 set histories (%d accepted, %d refused)", accepted, refused)
}

func FuzzBindSelectedSetBounded(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 2, 3}, {0xff, 0x55, 0xaa, 0x03, 0x81}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 64 {
			raw = raw[:64]
		}
		rng := rand.New(rand.NewSource(seedFor(raw)))
		blocksCount, pages := 2+rng.Intn(5), 2+rng.Intn(7)
		geometry := ftleraseroleevidence.Geometry{BlockCount: int64(blocksCount), PagesPerBlock: int64(pages), MaxCompletedErases: 7}
		incomplete, counts, markers := make([]bool, blocksCount), make([]uint64, blocksCount), make([]int, blocksCount)
		selections := make([]ftleraseintentset.Selection, 0, blocksCount+1)
		for block := 0; block < blocksCount; block++ {
			incomplete[block] = rng.Intn(2) == 1
			counts[block], markers[block] = uint64(rng.Intn(8)), rng.Intn(1<<pages)
			if incomplete[block] {
				seq := uint64(1 + rng.Intn(20))
				selections = append(selections, ftleraseintentset.Selection{Block: int64(block), Sequence: seq,
					Record: selectedIntent(int64(block), seq, counts[block], rng.Intn(1<<pages), pages)})
			}
		}
		blocks := image(blocksCount, pages, incomplete, counts, markers)
		if len(raw) > 0 {
			switch raw[0] % 6 {
			case 0:
				selections = nil
			case 1:
				selections = append(selections, ftleraseintentset.Selection{Block: int64(blocksCount)})
			case 2:
				if len(selections) > 0 {
					selections[0].Sequence++
				}
			case 3:
				blocks = blocks[:len(blocks)-1]
			case 4:
				if len(selections) > 0 {
					selections = append(selections, selections[0])
				}
			case 5:
				if len(blocks) > 0 {
					blocks[0].Pages = blocks[0].Pages[:0]
				}
			}
		}
		want, wantErr := modelSet(geometry, blocks, selections)
		got, err := ftleraseintentset.BindSelectedSet(geometry, blocks, selections)
		if err != wantErr || !sameBindings(got, want) {
			t.Fatalf("raw=%x got=%#v/%v want=%#v/%v", raw, got, err, want, wantErr)
		}
	})
}

func modelSet(geometry ftleraseroleevidence.Geometry, blocks []nandblockerasecuts.Block, selections []ftleraseintentset.Selection) ([]ftlprotectederaseintent.Binding, error) {
	if geometry.BlockCount < 1 || geometry.PagesPerBlock < 1 || geometry.BlockCount > 128 || geometry.PagesPerBlock > 128 || geometry.BlockCount > 128/geometry.PagesPerBlock || geometry.BlockCount*geometry.PagesPerBlock < 2 {
		return nil, ftleraseroleevidence.ErrInvalidGeometry
	}
	if geometry.MaxCompletedErases > 9007199254740991 {
		return nil, ftleraseroleevidence.ErrInvalidEraseCount
	}
	if int64(len(blocks)) != geometry.BlockCount {
		return nil, ftleraseintentset.ErrBlockCountMismatch
	}
	for _, block := range blocks {
		if int64(len(block.Pages)) != geometry.PagesPerBlock {
			return nil, ftleraseintentset.ErrPageCountMismatch
		}
		if block.CompletedErases > geometry.MaxCompletedErases {
			return nil, ftleraseroleevidence.ErrInvalidEraseCount
		}
	}
	seen := make([]bool, len(blocks))
	indexes := make([]int, len(blocks))
	for index, selection := range selections {
		if selection.Block < 0 || selection.Block >= geometry.BlockCount {
			return nil, ftleraseintentset.ErrSelectionOutOfRange
		}
		block := int(selection.Block)
		if !blocks[block].IncompleteErase {
			return nil, ftleraseintentset.ErrSelectionForCompletedBlock
		}
		if seen[block] {
			return nil, ftleraseintentset.ErrDuplicateSelection
		}
		seen[block], indexes[block] = true, index
	}
	for block, value := range blocks {
		if value.IncompleteErase && !seen[block] {
			return nil, ftleraseintentset.ErrMissingSelection
		}
	}
	result := make([]ftlprotectederaseintent.Binding, 0, len(selections))
	for index, block := range blocks {
		if !block.IncompleteErase || !seen[index] {
			continue
		}
		selection := selections[indexes[index]]
		markers := make([]bool, len(block.Pages))
		for page, value := range block.Pages {
			markers[page] = value.Programmed
		}
		binding, err := ftlprotectederaseintent.Bind(geometry, selection.Sequence, selection.Record,
			ftleraseroleevidence.BlockObservation{Block: int64(index), CompletedErases: block.CompletedErases, IncompleteErase: true, Programmed: markers})
		if err != nil {
			return nil, err
		}
		result = append(result, binding)
	}
	return result, nil
}

func sameBindings(a, b []ftlprotectederaseintent.Binding) bool {
	if (a == nil) != (b == nil) || len(a) != len(b) {
		return false
	}
	for index := range a {
		left, right := a[index], b[index]
		if left.MetadataBlock != right.MetadataBlock || left.MetadataPage != right.MetadataPage || left.MetadataCompletedErases != right.MetadataCompletedErases ||
			left.TargetBlock != right.TargetBlock || left.TargetCompletedErases != right.TargetCompletedErases || left.Sequence != right.Sequence || !reflect.DeepEqual(left.Roles, right.Roles) {
			return false
		}
	}
	return true
}

func seedFor(raw []byte) int64 {
	var value uint64 = 1469598103934665603
	for _, byteValue := range raw {
		value = (value ^ uint64(byteValue)) * 1099511628211
	}
	return int64(value)
}
