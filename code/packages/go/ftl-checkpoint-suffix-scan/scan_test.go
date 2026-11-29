package ftlcheckpointsuffixscan

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadataappendprefix "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-append-prefix"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatacheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func testLayout(t *testing.T) ftlmetadatacheckpointlayout.Layout {
	t.Helper()
	metadata, err := ftlmetadatalayout.New(4, 4, []int64{0, 1})
	if err != nil {
		t.Fatal(err)
	}
	layout, err := ftlmetadatacheckpointlayout.New(metadata, []int64{0}, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	return layout
}

func emptyCheckpoint(t *testing.T) []byte {
	t.Helper()
	frame, err := ftlmetadatacheckpointrecord.Encode(ftlmetadatacheckpointrecord.Record{LogicalPages: 1, PhysicalPages: 2})
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func committedMapping(t *testing.T, seq uint64) nandpageprogramcuts.PageState {
	t.Helper()
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: seq, Logical: 0, Physical: int64(seq)}
	page, err := ftlmappingrecordpage.EncodeSlot(record)
	if err != nil {
		t.Fatal(err)
	}
	result, err := nandpageprogramcuts.Apply(53, erasedPage(), page[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	return result.State
}

func erasedPage() nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, 53)}
}

func TestCleanSuffixPhysicalBoundaryControl(t *testing.T) {
	layout := testLayout(t)
	reservation, err := layout.Reserve(ftlmetadatacheckpointlayout.BankA, int64(len(emptyCheckpoint(t))), 2)
	if err != nil {
		t.Fatal(err)
	}
	first := committedMapping(t, 1)
	media := map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState{reservation.Fragments[0]: erasedPage(), reservation.Suffix[0]: first, reservation.Suffix[1]: erasedPage()}
	var trace []ftlmetadatacheckpointlayout.Slot
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, int64(len(emptyCheckpoint(t))), ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		trace = append(trace, slot)
		return media[slot], nil
	})
	if !reflect.DeepEqual(trace, reservation.Suffix) {
		t.Fatalf("suffix trace must exclude checkpoint: trace=%v want %v", trace, reservation.Suffix)
	}
	if err != nil {
		t.Fatal(err)
	}
	want := Result{Cursor: got.Cursor, Accepted: []ftlmetadatarecordslot.Observation{{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 1}}}, Next: reservation.Suffix[1], HasNext: true}
	if !reflect.DeepEqual(got, want) {
		t.Fatalf("Scan=%#v want %#v", got, want)
	}
}

func TestExactRetryConsumesSlotWithoutDuplicatingRecord(t *testing.T) {
	layout := testLayout(t)
	frame := emptyCheckpoint(t)
	reservation, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, int64(len(frame)), 2)
	row := committedMapping(t, 1)
	seed, err := ftlmetadatarecordslot.Inspect(row)
	if err != nil {
		t.Fatal(err)
	}
	cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(seed)
	if err != nil {
		t.Fatal(err)
	}
	media := map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState{reservation.Suffix[0]: row, reservation.Suffix[1]: row}
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, int64(len(frame)), cursor, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return media[slot], nil
	})
	if err != nil {
		t.Fatal(err)
	}
	if got.Cursor != cursor || len(got.Accepted) != 0 || got.HasNext {
		t.Fatalf("retry result=%#v", got)
	}
}

func TestCleanProgrammedAfterHoleControl(t *testing.T) {
	layout := testLayout(t)
	frame := emptyCheckpoint(t)
	reservation, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, int64(len(frame)), 2)
	media := map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState{reservation.Suffix[0]: erasedPage(), reservation.Suffix[1]: committedMapping(t, 1)}
	var calls int
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, int64(len(frame)), ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		calls++
		return media[slot], nil
	})
	if err != ftlmetadataappendprefix.ErrAppendPosition || !reflect.DeepEqual(got, Result{}) || calls != 2 {
		t.Fatalf("expected append-position refusal after erased slot: Scan=%#v err=%v calls=%d", got, err, calls)
	}
}

func TestSpentPageAfterHoleUsesSameAppendRefusal(t *testing.T) {
	layout := testLayout(t)
	frame := emptyCheckpoint(t)
	reservation, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, int64(len(frame)), 2)
	spent, err := nandpageprogramcuts.Apply(53, erasedPage(), bytes.Repeat([]byte{0xff}, 53), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil || spent.Acknowledged || !spent.State.Programmed {
		t.Fatalf("make spent page: %#v %v", spent, err)
	}
	media := map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState{reservation.Suffix[0]: erasedPage(), reservation.Suffix[1]: spent.State}
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, int64(len(frame)), ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return media[slot], nil
	})
	if !reflect.DeepEqual(got, Result{}) || err != ftlmetadataappendprefix.ErrAppendPosition {
		t.Fatalf("spent after hole: %#v %v", got, err)
	}
}

func TestFullSuffixHasNoNextCoordinate(t *testing.T) {
	layout := testLayout(t)
	frame := emptyCheckpoint(t)
	reservation, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, int64(len(frame)), 2)
	media := map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState{reservation.Suffix[0]: committedMapping(t, 1), reservation.Suffix[1]: committedMapping(t, 2)}
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, int64(len(frame)), ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return media[slot], nil
	})
	if err != nil || len(got.Accepted) != 2 || got.Cursor == (ftlmetadatareplayorder.Cursor{}) || got.HasNext {
		t.Fatalf("full suffix=%#v err=%v", got, err)
	}
}

func TestReadErrorIdentityAndPreflight(t *testing.T) {
	layout := testLayout(t)
	if got, err := Scan(layout, ftlmetadatacheckpointlayout.Bank(3), 16, ftlmetadatareplayorder.Cursor{}, nil); !reflect.DeepEqual(got, Result{}) || err != ftlmetadatacheckpointlayout.ErrInvalidBank {
		t.Fatalf("bank precedence: %#v %v", got, err)
	}
	if got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, 16, ftlmetadatareplayorder.Cursor{}, nil); !reflect.DeepEqual(got, Result{}) || err != ErrNilReader {
		t.Fatalf("nil reader: %#v %v", got, err)
	}
	boom := errors.New("reader sentinel")
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, 16, ftlmetadatareplayorder.Cursor{}, func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return nandpageprogramcuts.PageState{}, boom
	})
	if !reflect.DeepEqual(got, Result{}) || err != boom {
		t.Fatalf("read error identity: %#v %v", got, err)
	}
}

func TestLowerFramingAndFamilyRefusalsRemainExact(t *testing.T) {
	layout := testLayout(t)
	frame := emptyCheckpoint(t)
	reservation, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, int64(len(frame)), 2)
	unknown := committedMapping(t, 1)
	unknown.Bytes = append([]byte(nil), unknown.Bytes...)
	copy(unknown.Bytes[:4], "BAD!")
	cases := []struct {
		name string
		page nandpageprogramcuts.PageState
		want error
	}{
		{"bad width", nandpageprogramcuts.PageState{Bytes: []byte{1}}, nandpageprogramcuts.ErrInvalidPageState},
		{"unknown committed family", unknown, ftlmetadatarecordslot.ErrUnknownFamily},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, int64(len(frame)), ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				if slot == reservation.Suffix[0] {
					return test.page, nil
				}
				return erasedPage(), nil
			})
			if !reflect.DeepEqual(got, Result{}) || err != test.want {
				t.Fatalf("lower refusal = %#v/%v, want zero/%v", got, err, test.want)
			}
		})
	}
}

func TestEmptySuffixReturnsInitialCursorWithoutReads(t *testing.T) {
	metadata, err := ftlmetadatalayout.New(3, 2, []int64{0, 1})
	if err != nil {
		t.Fatal(err)
	}
	layout, err := ftlmetadatacheckpointlayout.New(metadata, []int64{0}, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	initial, err := ftlmetadatareplayorder.RestoreCheckpoint(ftlmetadatarecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 1}})
	if err != nil {
		t.Fatal(err)
	}
	calls := 0
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, 16, initial, func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		calls++
		return erasedPage(), nil
	})
	if err != nil || got.Cursor != initial || got.Accepted != nil || got.HasNext || calls != 0 {
		t.Fatalf("empty suffix=%#v err=%v reads=%d", got, err, calls)
	}
}

func TestMixedFamilyGapAndReadFaultAtEachSuffixPosition(t *testing.T) {
	layout := testLayout(t)
	frame := emptyCheckpoint(t)
	reservation, err := layout.Reserve(ftlmetadatacheckpointlayout.BankA, int64(len(frame)), 2)
	if err != nil {
		t.Fatal(err)
	}
	intentPage, err := ftlmetadatarecordslot.EncodeEraseIntentSlot(ftleraseroleevidence.RetainedIntent{Sequence: 2, Block: 1, CompletedErases: 1, Stale: []bool{true, false, false, false}})
	if err != nil {
		t.Fatal(err)
	}
	// Build a committed intent slot with the explicit fully durable media cut.
	programmed, err := nandpageprogramcuts.Apply(53, erasedPage(), intentPage[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	first := committedMapping(t, 1)
	media := map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState{reservation.Suffix[0]: first, reservation.Suffix[1]: programmed.State}
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, int64(len(frame)), ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return media[slot], nil
	})
	if err != nil || len(got.Accepted) != 2 || got.Accepted[1].Family != ftlmetadatarecordslot.EraseIntent || got.HasNext {
		t.Fatalf("mixed scan=%#v err=%v", got, err)
	}
	for failAt := 1; failAt <= 2; failAt++ {
		boom := errors.New("suffix read fault")
		calls := 0
		partial, gotErr := Scan(layout, ftlmetadatacheckpointlayout.BankA, int64(len(frame)), ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			calls++
			if calls == failAt {
				return nandpageprogramcuts.PageState{}, boom
			}
			return media[slot], nil
		})
		if gotErr != boom || !reflect.DeepEqual(partial, Result{}) || calls != failAt {
			t.Fatalf("fault %d: result=%#v err=%v calls=%d", failAt, partial, gotErr, calls)
		}
	}
}

func TestCallbackMayReusePageBuffer(t *testing.T) {
	layout := testLayout(t)
	frame := emptyCheckpoint(t)
	reservation, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, int64(len(frame)), 2)
	first := committedMapping(t, 1)
	shared := make([]byte, 53)
	var index int
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, int64(len(frame)), ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if slot == reservation.Suffix[0] {
			copy(shared, first.Bytes)
			index = 1
		} else {
			for i := range shared {
				shared[i] = 0xff
			}
			index = 2
		}
		return nandpageprogramcuts.PageState{Bytes: shared, Programmed: index == 1}, nil
	})
	if err != nil || len(got.Accepted) != 1 || got.Accepted[0].Mapping.Sequence != 1 || got.Next != reservation.Suffix[1] {
		t.Fatalf("reused callback buffer result=%#v err=%v", got, err)
	}
}

func FuzzScanShape(f *testing.F) {
	f.Add(byte(0), byte(0))
	f.Add(byte(1), byte(1))
	f.Fuzz(func(t *testing.T, state, fail byte) {
		layout := testLayout(t)
		frame := emptyCheckpoint(t)
		reservation, err := layout.Reserve(ftlmetadatacheckpointlayout.BankA, int64(len(frame)), 2)
		if err != nil {
			t.Fatal(err)
		}
		page := erasedPage()
		if state%2 == 1 {
			page = committedMapping(t, 1)
		}
		calls := 0
		_, _ = Scan(layout, ftlmetadatacheckpointlayout.BankA, int64(len(frame)), ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			calls++
			if fail%3 == 0 && calls == int(fail%2)+1 {
				return nandpageprogramcuts.PageState{}, errors.New("fuzz read")
			}
			if slot == reservation.Suffix[0] {
				return page, nil
			}
			return erasedPage(), nil
		})
	})
}
