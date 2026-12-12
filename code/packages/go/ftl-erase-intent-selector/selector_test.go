package ftleraseintentselector

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseintentset "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-set"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestSelectUniquePreservesObservationAndDetachesMask(t *testing.T) {
	mask := []bool{true, false, true}
	want := intentObservation(6, 2, 4, mask, 5, 9)
	accepted := []ftlmetadatarecordreader.Observation{
		mappingObservation(1, 2, 4, 0, 1),
		intentObservation(2, 2, 3, []bool{true}, 3, 4), // stale generation
		intentObservation(3, 1, 4, []bool{true}, 4, 5), // other target
		intentObservation(4, 2, 5, []bool{true}, 5, 6), // future generation mismatch
		want,
	}
	got, err := SelectUnique(2, 4, accepted)
	if err != nil {
		t.Fatalf("H3B_WITNESS_UNIQUE: select=%+v err=%v", got, err)
	}
	if got.Block != 2 || got.Sequence != 6 || got.Record.Block != 5 || got.Record.Page != 9 ||
		got.Record.CompletedErases != 99 || !reflect.DeepEqual(got.Record.Slot.EraseIntent, want.Slot.EraseIntent) {
		t.Fatalf("observation provenance or record lost: %+v", got)
	}
	wantRoles := append([]bool(nil), got.Record.Slot.EraseIntent.Stale...)
	mask[0] = false
	if !reflect.DeepEqual(got.Record.Slot.EraseIntent.Stale, wantRoles) {
		t.Fatalf("returned mask aliases input: got=%v want=%v", got.Record.Slot.EraseIntent.Stale, wantRoles)
	}
	got.Record.Slot.EraseIntent.Stale[2] = false
	if !reflect.DeepEqual(accepted[4].Slot.EraseIntent.Stale, []bool{false, false, true}) {
		t.Fatal("selection mask mutation reached accepted window")
	}
}

func TestSelectUniqueMissingAndAmbiguousReturnZero(t *testing.T) {
	if got, err := SelectUnique(0, 0, nil); !errors.Is(err, ErrMissingIntent) || !reflect.DeepEqual(got, ftleraseintentset.Selection{}) {
		t.Fatalf("H3B_WITNESS_MISSING: missing=%+v err=%v", got, err)
	}
	for name, rows := range map[string][]ftlmetadatarecordreader.Observation{
		"different masks": {
			intentObservation(1, 0, 0, []bool{true, false}, 4, 3),
			intentObservation(2, 0, 0, []bool{true, true}, 4, 8),
		},
		"same masks different sequences": {
			intentObservation(4, 0, 0, []bool{true, false}, 4, 5),
			intentObservation(5, 0, 0, []bool{true, false}, 7, 2),
		},
	} {
		t.Run(name, func(t *testing.T) {
			got, err := SelectUnique(0, 0, rows)
			if !errors.Is(err, ErrAmbiguousIntent) || !reflect.DeepEqual(got, ftleraseintentset.Selection{}) {
				t.Fatalf("H3B_WITNESS_AMBIGUITY: selection=%+v err=%v", got, err)
			}
		})
	}
}

func TestSelectUniqueRejectsTargetBeforeScanning(t *testing.T) {
	accepted := []ftlmetadatarecordreader.Observation{intentObservation(1, 0, 0, []bool{true}, 0, 0)}
	for _, test := range []struct {
		name  string
		block int64
		gen   uint64
	}{
		{name: "negative block", block: -1, gen: 0},
		{name: "portable generation overflow", block: 0, gen: ftleraseintentrecord.MaxCompletedErases + 1},
	} {
		t.Run(test.name, func(t *testing.T) {
			got, err := SelectUnique(test.block, test.gen, accepted)
			if !errors.Is(err, ErrInvalidTarget) || !reflect.DeepEqual(got, ftleraseintentset.Selection{}) {
				t.Fatalf("invalid target result=%+v err=%v", got, err)
			}
		})
	}
	max, err := SelectUnique(0, ftleraseintentrecord.MaxCompletedErases, []ftlmetadatarecordreader.Observation{
		intentObservation(7, 0, ftleraseintentrecord.MaxCompletedErases, []bool{true}, 2, 6),
	})
	if err != nil || max.Sequence != 7 {
		t.Fatalf("portable ceiling target selection=%+v err=%v", max, err)
	}
}

func TestSelectUniqueFiniteIndependentModel(t *testing.T) {
	checked := 0
	for target := int64(0); target < 2; target++ {
		for generation := uint64(0); generation < 2; generation++ {
			// Six independent categories: exact mask A, exact mask B, stale,
			// future, different target, and a mapping record.
			staleTarget, staleGeneration := target, generation
			if generation > 0 {
				staleGeneration--
			} else {
				staleTarget++
			}
			categories := []ftlmetadatarecordreader.Observation{
				intentObservation(1, target, generation, []bool{true, false}, 5, 0),
				intentObservation(2, target, generation, []bool{true, true}, 4, 1),
				intentObservation(3, staleTarget, staleGeneration, []bool{true}, 3, 2),
				intentObservation(4, target, generation+1, []bool{true}, 2, 3),
				intentObservation(5, target+1, generation, []bool{true}, 1, 4),
				mappingObservation(6, target, generation, 6, 5),
			}
			for code := 0; code < 6*6*6; code++ {
				value := code
				rows := make([]ftlmetadatarecordreader.Observation, 0, 3)
				for item := 0; item < 3; item++ {
					rows = append(rows, cloneObservation(categories[value%6]))
					value /= 6
					rows[len(rows)-1].Slot.EraseIntent.Sequence = uint64(item + 1)
					if rows[len(rows)-1].Slot.Family == ftlmetadatarecordslot.Mapping {
						rows[len(rows)-1].Slot.Mapping.Sequence = uint64(item + 1)
					}
				}
				model, modelErr := modelSelect(target, generation, rows)
				got, gotErr := SelectUnique(target, generation, rows)
				if !errors.Is(gotErr, modelErr) || !reflect.DeepEqual(got, model) {
					t.Fatalf("target=%d generation=%d rows=%+v got=%+v/%v model=%+v/%v", target, generation, rows, got, gotErr, model, modelErr)
				}
				checked++
			}
		}
	}
	if checked != 864 {
		t.Fatalf("checked %d cases; want 864", checked)
	}
	t.Logf("independent bounded category model checked %d candidate windows", checked)
}

func TestH3aPhysicalJournalAmbiguityReachesSelector(t *testing.T) {
	const pageBytes = 53
	device, err := ftlnandrelocation.NewWithEraseBlocks(1, 4, pageBytes, 2, 5)
	if err != nil {
		t.Fatal(err)
	}
	allOnes := bytes.Repeat([]byte{0xff}, pageBytes)
	device, _, err = device.ProgramUnownedPage(0, 1, allOnes, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	first, err := device.CaptureEraseIntent(0, 1)
	if err != nil {
		t.Fatal(err)
	}
	device = programIntentOnMedia(t, device, 1, first, 0, pageBytes)
	device, _, err = device.ProgramUnownedPage(0, 0, allOnes, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	second, err := device.CaptureEraseIntent(0, 2)
	if err != nil {
		t.Fatal(err)
	}
	device = programIntentOnMedia(t, device, 1, second, 1, pageBytes)
	device, _, err = device.EraseBlock(0, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatal(err)
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	if !media.Blocks[0].IncompleteErase || media.Blocks[0].CompletedErases != 0 || media.Blocks[0].Pages[0].Programmed || !media.Blocks[0].Pages[1].Programmed ||
		!bytes.Equal(media.Blocks[0].Pages[0].Bytes, media.Blocks[0].Pages[1].Bytes) {
		t.Fatalf("H3a target image changed: %+v", media.Blocks[0])
	}
	profile, err := nandinservicereadfaults.New(2, 2)
	if err != nil {
		t.Fatal(err)
	}
	accepted := make([]ftlmetadatarecordreader.Observation, 0, 2)
	var cursor ftlmetadatareplayorder.Cursor
	for page := int64(0); page < 2; page++ {
		observation, readErr := ftlmetadatarecordreader.ObserveSlot(media.Blocks[1], profile, 1, page)
		if readErr != nil {
			t.Fatal(readErr)
		}
		if observation.Block != 1 || observation.Page != page || observation.Slot.State != ftlmappingrecordpage.Committed || observation.Slot.Family != ftlmetadatarecordslot.EraseIntent {
			t.Fatalf("H3a journal observation %d=%+v", page, observation)
		}
		next, outcome, admitErr := ftlmetadatareplayorder.Admit(cursor, observation.Slot)
		if admitErr != nil || outcome.Kind != ftlmetadatareplayorder.Accepted {
			t.Fatalf("H3a H1 admission page=%d outcome=%+v err=%v", page, outcome, admitErr)
		}
		cursor = next
		accepted = append(accepted, observation)
	}
	if len(accepted) != 2 || accepted[0].Slot.EraseIntent.Sequence != 1 || accepted[1].Slot.EraseIntent.Sequence != 2 ||
		!reflect.DeepEqual(accepted[0].Slot.EraseIntent.Stale, []bool{false, true}) || !reflect.DeepEqual(accepted[1].Slot.EraseIntent.Stale, []bool{true, true}) {
		t.Fatalf("H3a accepted records=%+v", accepted)
	}
	got, selectErr := SelectUnique(0, 0, accepted)
	if selectErr != ErrAmbiguousIntent || !reflect.DeepEqual(got, ftleraseintentset.Selection{}) {
		t.Fatalf("H3B_WITNESS_H3A_AMBIGUITY: selection=%+v err=%v", got, selectErr)
	}

	geometry := ftleraseroleevidence.Geometry{BlockCount: 2, PagesPerBlock: 2, MaxCompletedErases: 5}
	if bindings, bindErr := BindWindow(geometry, media.Blocks, accepted); bindErr != ErrAmbiguousIntent || bindings != nil {
		t.Fatalf("H3D1_WITNESS_PHYSICAL_AMBIGUITY: bindings=%+v err=%v", bindings, bindErr)
	}
	for index, expected := range [][]ftlpagemap.PhysicalStatus{{ftlpagemap.Free, ftlpagemap.Stale}, {ftlpagemap.Stale, ftlpagemap.Stale}} {
		selection, oneErr := SelectUnique(0, 0, accepted[index:index+1])
		if oneErr != nil {
			t.Fatal(oneErr)
		}
		bindings, bindErr := ftleraseintentset.BindSelectedSet(geometry, media.Blocks, []ftleraseintentset.Selection{selection})
		if bindErr != nil || len(bindings) != 1 || bindings[0].MetadataBlock != 1 || bindings[0].MetadataPage != int64(index) || !reflect.DeepEqual(bindings[0].Roles, expected) {
			t.Fatalf("single record %d binding=%+v err=%v; want roles=%v", index, bindings, bindErr, expected)
		}
	}
}

func FuzzSelectUniqueAcceptedWindow(f *testing.F) {
	f.Add([]byte{0, 0, 0, 1, 0, 0, 1, 3, 1, 0, 2})
	f.Add([]byte{1, 1, 3, 0, 1, 1, 1, 2, 2, 0, 1, 4})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, data []byte) {
		if len(data) > 512 {
			data = data[:512]
		}
		var target int64
		var generation uint64
		if len(data) >= 8 {
			target = int64(int8(data[0]))
			generation = uint64(data[1])
		}
		var tail []byte
		if len(data) > 2 {
			tail = data[2:]
		}
		rows := fuzzObservations(tail)
		want, wantErr := modelSelect(target, generation, rows)
		got, gotErr := SelectUnique(target, generation, rows)
		if !errors.Is(gotErr, wantErr) || !reflect.DeepEqual(got, want) {
			t.Fatalf("fuzz mismatch target=%d generation=%d got=%+v/%v want=%+v/%v", target, generation, got, gotErr, want, wantErr)
		}
	})
}

func intentObservation(sequence uint64, target int64, generation uint64, stale []bool, metadataBlock, metadataPage int64) ftlmetadatarecordreader.Observation {
	return ftlmetadatarecordreader.Observation{
		Block: metadataBlock, Page: metadataPage, CompletedErases: 99,
		Slot: ftlmetadatarecordslot.Observation{
			State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.EraseIntent,
			EraseIntent: ftleraseroleevidence.RetainedIntent{Sequence: sequence, Block: target, CompletedErases: generation, Stale: stale},
		},
	}
}

func mappingObservation(sequence uint64, target int64, generation uint64, metadataBlock, metadataPage int64) ftlmetadatarecordreader.Observation {
	return ftlmetadatarecordreader.Observation{
		Block: metadataBlock, Page: metadataPage, CompletedErases: generation,
		Slot: ftlmetadatarecordslot.Observation{
			State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping,
			Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: sequence, Logical: 0, Physical: 0},
		},
	}
}

func modelSelect(target int64, generation uint64, accepted []ftlmetadatarecordreader.Observation) (ftleraseintentset.Selection, error) {
	if target < 0 || generation > ftleraseintentrecord.MaxCompletedErases {
		return ftleraseintentset.Selection{}, ErrInvalidTarget
	}
	var selected ftlmetadatarecordreader.Observation
	count := 0
	for _, record := range accepted {
		if record.Slot.Family != ftlmetadatarecordslot.EraseIntent {
			continue
		}
		intent := record.Slot.EraseIntent
		if intent.Block != target || intent.CompletedErases != generation {
			continue
		}
		count++
		if count == 1 {
			selected = record
		}
	}
	if count == 0 {
		return ftleraseintentset.Selection{}, ErrMissingIntent
	}
	if count != 1 {
		return ftleraseintentset.Selection{}, ErrAmbiguousIntent
	}
	selected.Slot.EraseIntent.Stale = append([]bool(nil), selected.Slot.EraseIntent.Stale...)
	return ftleraseintentset.Selection{Block: target, Sequence: selected.Slot.EraseIntent.Sequence, Record: selected}, nil
}

func cloneObservation(input ftlmetadatarecordreader.Observation) ftlmetadatarecordreader.Observation {
	input.Slot.EraseIntent.Stale = append([]bool(nil), input.Slot.EraseIntent.Stale...)
	return input
}

func fuzzObservations(data []byte) []ftlmetadatarecordreader.Observation {
	if len(data) > 8*6 {
		data = data[:8*6]
	}
	rows := make([]ftlmetadatarecordreader.Observation, 0, len(data)/6)
	for offset := 0; offset+5 < len(data); offset += 6 {
		kind := data[offset] & 1
		seq := uint64(len(rows) + 1)
		if kind == 0 {
			width := int(data[offset+4]%8) + 1
			stale := make([]bool, width)
			stale[0] = true
			for bit := 1; bit < width; bit++ {
				stale[bit] = data[offset+5]&(1<<uint(bit)) != 0
			}
			rows = append(rows, intentObservation(seq, int64(data[offset+1]%4), uint64(data[offset+2]%4), stale, int64(data[offset+3]%4), int64(len(rows))))
		} else {
			rows = append(rows, mappingObservation(seq, int64(data[offset+1]%4), uint64(data[offset+2]%4), int64(data[offset+3]%4), int64(len(rows))))
		}
	}
	return rows
}

func programIntentOnMedia(t *testing.T, device ftlnandrelocation.Device, block int64, intent ftleraseroleevidence.RetainedIntent, page int64, pageSize int) ftlnandrelocation.Device {
	t.Helper()
	frame, err := ftleraseintentrecord.Encode(intent)
	if err != nil {
		t.Fatal(err)
	}
	payload := make([]byte, pageSize)
	copy(payload, frame[:])
	payload[ftleraseintentrecord.FrameSize] = 0
	next, receipt, err := device.ProgramUnownedPage(block, page, payload, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || !receipt.Programmed || !receipt.Acknowledged {
		t.Fatalf("persist intent seq=%d receipt=%+v err=%v", intent.Sequence, receipt, err)
	}
	return next
}
