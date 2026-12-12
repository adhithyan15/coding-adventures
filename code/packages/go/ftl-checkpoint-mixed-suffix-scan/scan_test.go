package ftlcheckpointmixedsuffixscan

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"errors"
	"hash/crc32"
	"reflect"
	"testing"

	ftlleadintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-lead-erase-intent-record"
	ftlcheckpointsuffixrecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-suffix-record-slot"
	ftleraseintentrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-record"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadataappendprefix "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-append-prefix"
	ftlmetadatacheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const (
	frameBytes        = int64(72)
	pageBytes         = 53
	goldenFTLR        = "46544c520100000101000000000000000200000000000000000000000000000001000000000000000000000000000000a8b77515"
	goldenFTLRMaximum = "46544c5201017f80ffffffffffffffffffffffffffffffffffffffffffff1f00010000000000000000000000000000800024147c"
)

type symbol struct {
	name        string
	page        nandpageprogramcuts.PageState
	state       ftlmappingrecordpage.SlotState
	frame       [52]byte
	observation ftlcheckpointsuffixrecordslot.Observation
}

func layoutFixture(t testing.TB, pagesPerBlock int64) ftlmetadatacheckpointlayout.Layout {
	t.Helper()
	metadata, err := ftlmetadatalayout.New(8, pagesPerBlock, []int64{0, 1, 2, 3})
	if err != nil {
		t.Fatal(err)
	}
	layout, err := ftlmetadatacheckpointlayout.New(metadata, []int64{0, 1}, []int64{2, 3})
	if err != nil {
		t.Fatal(err)
	}
	return layout
}

func zeroSuffixLayout(t testing.TB) ftlmetadatacheckpointlayout.Layout {
	t.Helper()
	metadata, err := ftlmetadatalayout.New(4, 2, []int64{0, 1})
	if err != nil {
		t.Fatal(err)
	}
	layout, err := ftlmetadatacheckpointlayout.New(metadata, []int64{0}, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	return layout
}

func erasedPage() nandpageprogramcuts.PageState {
	return nandpageprogramcuts.PageState{Bytes: bytes.Repeat([]byte{0xff}, pageBytes)}
}

func committedPage(frame [52]byte) nandpageprogramcuts.PageState {
	page := erasedPage()
	copy(page.Bytes[:52], frame[:])
	page.Bytes[52] = 0
	page.Programmed = true
	return page
}

func spentPage(t testing.TB) nandpageprogramcuts.PageState {
	t.Helper()
	outcome, err := nandpageprogramcuts.Apply(pageBytes, erasedPage(), bytes.Repeat([]byte{0xff}, pageBytes), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0})
	if err != nil || outcome.Acknowledged || !outcome.State.Programmed {
		t.Fatalf("make spent page: outcome=%#v err=%v", outcome, err)
	}
	return outcome.State
}

func decodeFrame(t testing.TB, text string) [52]byte {
	t.Helper()
	decoded, err := hex.DecodeString(text)
	if err != nil || len(decoded) != 52 {
		t.Fatalf("bad frame width=%d err=%v", len(decoded), err)
	}
	var frame [52]byte
	copy(frame[:], decoded)
	return frame
}

func frameAt(t testing.TB, base [52]byte, sequence uint64, bank byte) [52]byte {
	t.Helper()
	frame := base
	frame[5] = bank
	binary.LittleEndian.PutUint64(frame[8:16], sequence)
	binary.LittleEndian.PutUint32(frame[48:52], crc32.Checksum(frame[:48], crc32.MakeTable(crc32.Castagnoli)))
	return frame
}

func committedMapping(t testing.TB, sequence uint64, logical, physical int64) symbol {
	t.Helper()
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: sequence, Logical: logical, Physical: physical}
	frame, err := ftlmappingrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	page, err := ftlmappingrecordpage.Program(erasedPage(), record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || !page.Acknowledged || !bytes.Equal(page.State.Bytes[:52], frame[:]) {
		t.Fatalf("program mapping rank=%d: %v", sequence, err)
	}
	obs := ftlcheckpointsuffixrecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlcheckpointsuffixrecordslot.Mapping, Frame: frame, Mapping: record}
	return symbol{name: "FTLM", page: page.State, state: ftlmappingrecordpage.Committed, frame: frame, observation: obs}
}

func committedIntent(t testing.TB, sequence uint64) symbol {
	t.Helper()
	record := ftleraseroleevidence.RetainedIntent{Sequence: sequence, Block: 1, CompletedErases: 2, Stale: []bool{true, false, true, false, false}}
	frame, err := ftleraseintentrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	payload, err := ftlmetadatarecordslot.EncodeEraseIntentSlot(record)
	if err != nil {
		t.Fatal(err)
	}
	page, err := nandpageprogramcuts.Apply(pageBytes, erasedPage(), payload[:], nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || !page.Acknowledged || !bytes.Equal(page.State.Bytes[:52], frame[:]) {
		t.Fatalf("program intent rank=%d: %v", sequence, err)
	}
	obs := ftlcheckpointsuffixrecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlcheckpointsuffixrecordslot.DataEraseIntent, Frame: frame, EraseIntent: record}
	return symbol{name: "FTLE", page: page.State, state: ftlmappingrecordpage.Committed, frame: frame, observation: obs}
}

func committedLead(t testing.TB, sequence uint64, bank byte) symbol {
	t.Helper()
	base := decodeFrame(t, goldenFTLR)
	frame := frameAt(t, base, sequence, bank)
	record, err := ftlleadintent.Decode(frame[:])
	if err != nil {
		t.Fatalf("decode generated FTLR rank=%d: %v", sequence, err)
	}
	obs := ftlcheckpointsuffixrecordslot.Observation{State: ftlmappingrecordpage.Committed, Family: ftlcheckpointsuffixrecordslot.LeadEraseIntent, Frame: frame, LeadIntent: record}
	return symbol{name: "FTLR", page: committedPage(frame), state: ftlmappingrecordpage.Committed, frame: frame, observation: obs}
}

func TestScanMixedCommittedFamiliesBothBankOrientations(t *testing.T) {
	layout := layoutFixture(t, 4)
	lead := committedLead(t, 1, 0)
	mapping := committedMapping(t, 2, 0, 4)
	intent := committedIntent(t, 3)
	for _, bank := range []ftlmetadatacheckpointlayout.Bank{ftlmetadatacheckpointlayout.BankA, ftlmetadatacheckpointlayout.BankB} {
		t.Run(map[ftlmetadatacheckpointlayout.Bank]string{ftlmetadatacheckpointlayout.BankA: "A", ftlmetadatacheckpointlayout.BankB: "B"}[bank], func(t *testing.T) {
			reservation, err := layout.Reserve(bank, frameBytes, 5)
			if err != nil {
				t.Fatal(err)
			}
			erased := symbol{name: "erased", page: erasedPage(), state: ftlmappingrecordpage.Erased}
			media := []symbol{lead, mapping, intent, erased, erased}
			bySlot := make(map[ftlmetadatacheckpointlayout.Slot]nandpageprogramcuts.PageState, len(media))
			for i, item := range media {
				bySlot[reservation.Suffix[i]] = item.page
			}
			var trace []ftlmetadatacheckpointlayout.Slot
			got, err := Scan(layout, bank, frameBytes, ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				trace = append(trace, slot)
				return bySlot[slot], nil
			})
			if err != nil {
				t.Fatal(err)
			}
			if !reflect.DeepEqual(trace, reservation.Suffix) {
				t.Fatalf("read order=%v want %v", trace, reservation.Suffix)
			}
			cursor, err := ftlmetadatareplayorder.RestoreValidatedFrame(intent.frame)
			if err != nil {
				t.Fatal(err)
			}
			want := Result{Cursor: cursor, Accepted: []ftlcheckpointsuffixrecordslot.Observation{lead.observation, mapping.observation, intent.observation}, Next: reservation.Suffix[3], HasNext: true}
			if !reflect.DeepEqual(got, want) {
				t.Fatalf("Scan=%#v want %#v", got, want)
			}
		})
	}
}

func TestFTLRFollowedByRealFTLM(t *testing.T) {
	layout := layoutFixture(t, 4)
	reservation, err := layout.Reserve(ftlmetadatacheckpointlayout.BankB, frameBytes, 5)
	if err != nil {
		t.Fatal(err)
	}
	lead := committedLead(t, 1, 0)
	mapping := committedMapping(t, 2, 7, 11)
	media := []symbol{lead, mapping}
	calls := 0
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankB, frameBytes, ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if slot != reservation.Suffix[calls] {
			t.Fatalf("read %d at %v want %v", calls, slot, reservation.Suffix[calls])
		}
		if calls >= len(media) {
			calls++
			return erasedPage(), nil
		}
		page := media[calls].page
		calls++
		return page, nil
	})
	if err != nil || len(got.Accepted) != 2 || got.Accepted[0].Family != ftlcheckpointsuffixrecordslot.LeadEraseIntent || got.Accepted[1].Family != ftlcheckpointsuffixrecordslot.Mapping || calls != 5 {
		t.Fatalf("FTLR→FTLM scan=%#v err=%v calls=%d", got, err, calls)
	}
}

func TestExactRetrySpentAndErasedSlotsConsumePositions(t *testing.T) {
	layout := layoutFixture(t, 4)
	reservation, err := layout.Reserve(ftlmetadatacheckpointlayout.BankA, frameBytes, 5)
	if err != nil {
		t.Fatal(err)
	}
	first := committedMapping(t, 1, 0, 1)
	initial, err := ftlmetadatareplayorder.RestoreValidatedFrame(first.frame)
	if err != nil {
		t.Fatal(err)
	}
	intent := committedIntent(t, 2)
	spent := symbol{name: "spent", page: spentPage(t), state: ftlmappingrecordpage.Spent}
	erased := symbol{name: "erased", page: erasedPage(), state: ftlmappingrecordpage.Erased}
	media := []symbol{first, intent, intent, spent, erased}
	calls := 0
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, initial, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if slot != reservation.Suffix[calls] {
			t.Fatalf("read %d at %v want %v", calls, slot, reservation.Suffix[calls])
		}
		page := media[calls].page
		calls++
		return page, nil
	})
	if err != nil {
		t.Fatal(err)
	}
	final, err := ftlmetadatareplayorder.RestoreValidatedFrame(intent.frame)
	if err != nil {
		t.Fatal(err)
	}
	want := Result{Cursor: final, Accepted: []ftlcheckpointsuffixrecordslot.Observation{intent.observation}, Next: reservation.Suffix[4], HasNext: true}
	if !reflect.DeepEqual(got, want) || calls != 5 {
		t.Fatalf("retry/spent/erased result=%#v calls=%d want %#v", got, calls, want)
	}
}

func TestFullSuffixAndZeroSuffix(t *testing.T) {
	layout := layoutFixture(t, 4)
	reservation, err := layout.Reserve(ftlmetadatacheckpointlayout.BankA, frameBytes, 5)
	if err != nil {
		t.Fatal(err)
	}
	media := make([]symbol, 5)
	for i := range media {
		media[i] = committedMapping(t, uint64(i+1), int64(i), int64(i+1))
	}
	calls := 0
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if slot != reservation.Suffix[calls] {
			t.Fatalf("read order at %d: %v", calls, slot)
		}
		page := media[calls].page
		calls++
		return page, nil
	})
	if err != nil || len(got.Accepted) != 5 || got.HasNext || !reflect.DeepEqual(got.Accepted, []ftlcheckpointsuffixrecordslot.Observation{media[0].observation, media[1].observation, media[2].observation, media[3].observation, media[4].observation}) {
		t.Fatalf("full suffix=%#v err=%v", got, err)
	}

	empty := zeroSuffixLayout(t)
	initial := ftlmetadatareplayorder.Cursor{}
	zeroReads := 0
	got, err = Scan(empty, ftlmetadatacheckpointlayout.BankA, 16, initial, func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		zeroReads++
		return erasedPage(), nil
	})
	if err != nil || got.Cursor != initial || got.Accepted != nil || got.HasNext || got.Next != (ftlmetadatacheckpointlayout.Slot{}) || zeroReads != 0 {
		t.Fatalf("zero suffix=%#v err=%v reads=%d", got, err, zeroReads)
	}
	if got, err := Scan(empty, ftlmetadatacheckpointlayout.BankA, 16, initial, nil); err != ErrNilReader || !reflect.DeepEqual(got, Result{}) {
		t.Fatalf("nil reader on zero suffix=%#v err=%v", got, err)
	}
}

func TestLayoutNilReaderAndReadErrorPrecedence(t *testing.T) {
	layout := layoutFixture(t, 4)
	if got, err := Scan(layout, ftlmetadatacheckpointlayout.Bank(9), frameBytes, ftlmetadatareplayorder.Cursor{}, nil); err != ftlmetadatacheckpointlayout.ErrInvalidBank || !reflect.DeepEqual(got, Result{}) {
		t.Fatalf("layout before nil reader: %#v/%v", got, err)
	}
	if got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, ftlmetadatareplayorder.Cursor{}, nil); err != ErrNilReader || !reflect.DeepEqual(got, Result{}) {
		t.Fatalf("nil reader: %#v/%v", got, err)
	}
	boom := errors.New("read-fault-sentinel")
	calls := 0
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, ftlmetadatareplayorder.Cursor{}, func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		calls++
		return nandpageprogramcuts.PageState{}, boom
	})
	if err != boom || !reflect.DeepEqual(got, Result{}) || calls != 1 {
		t.Fatalf("read error identity/result/calls=%#v/%v/%d", got, err, calls)
	}
}

func TestReadFormatAndReplayRefusalsReturnZeroResult(t *testing.T) {
	layout := layoutFixture(t, 4)
	badUnknown := committedMapping(t, 1, 0, 1).page
	copy(badUnknown.Bytes[:4], "BAD!")
	badWidth := nandpageprogramcuts.PageState{Bytes: []byte{1}}
	badVersion := committedLead(t, 1, 0).page
	badVersion.Bytes[4] = 2
	binary.LittleEndian.PutUint32(badVersion.Bytes[48:52], crc32.Checksum(badVersion.Bytes[:48], crc32.MakeTable(crc32.Castagnoli)))
	cases := []struct {
		name  string
		pages []nandpageprogramcuts.PageState
		want  error
	}{
		{"unknown committed family", []nandpageprogramcuts.PageState{badUnknown}, ftlmetadatarecordslot.ErrUnknownFamily},
		{"bad width", []nandpageprogramcuts.PageState{badWidth}, nandpageprogramcuts.ErrInvalidPageState},
		{"FTLR codec refusal", []nandpageprogramcuts.PageState{badVersion}, ftlleadintent.ErrVersion},
		{"rank gap", []nandpageprogramcuts.PageState{committedLead(t, 3, 0).page}, ftlmetadatareplayorder.ErrGap},
		{"committed after erased hole", []nandpageprogramcuts.PageState{erasedPage(), committedLead(t, 3, 0).page}, ftlmetadataappendprefix.ErrAppendPosition},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			calls := 0
			got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				page := test.pages[calls]
				calls++
				return page, nil
			})
			if err != test.want || !reflect.DeepEqual(got, Result{}) || calls != len(test.pages) {
				t.Fatalf("refusal=%#v/%v calls=%d want exact %v after %d reads", got, err, calls, test.want, len(test.pages))
			}
		})
	}
}

func TestCallbackMayReuseRawPageBuffer(t *testing.T) {
	layout := layoutFixture(t, 4)
	reservation, err := layout.Reserve(ftlmetadatacheckpointlayout.BankA, frameBytes, 5)
	if err != nil {
		t.Fatal(err)
	}
	lead := committedLead(t, 1, 0)
	intent := committedIntent(t, 2)
	pages := []nandpageprogramcuts.PageState{lead.page, intent.page}
	shared := make([]byte, pageBytes)
	calls := 0
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if calls >= len(pages) {
			for i := range shared {
				shared[i] = 0xff
			}
			calls++
			return nandpageprogramcuts.PageState{Bytes: shared}, nil
		}
		if slot != reservation.Suffix[calls] {
			t.Fatalf("callback order %d: %v", calls, slot)
		}
		copy(shared, pages[calls].Bytes)
		programmed := pages[calls].Programmed
		calls++
		return nandpageprogramcuts.PageState{Bytes: shared, Programmed: programmed}, nil
	})
	if err != nil || len(got.Accepted) != 2 || got.Accepted[0].Frame != lead.frame || got.Accepted[1].Frame != intent.frame || !reflect.DeepEqual(got.Accepted[0].LeadIntent.Stale, lead.observation.LeadIntent.Stale) || !reflect.DeepEqual(got.Accepted[1].EraseIntent.Stale, intent.observation.EraseIntent.Stale) {
		t.Fatalf("reused buffer result=%#v err=%v", got, err)
	}
}

func TestCleanErasedHoleControl(t *testing.T) {
	layout := layoutFixture(t, 4)
	first := erasedPage()
	second := committedLead(t, 1, 0).page
	calls := 0
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, ftlmetadatareplayorder.Cursor{}, func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if calls == 0 {
			calls++
			return first, nil
		}
		calls++
		return second, nil
	})
	if err != ftlmetadataappendprefix.ErrAppendPosition || !reflect.DeepEqual(got, Result{}) || calls != 2 {
		t.Fatalf("erased hole must stop committed suffix: result=%#v err=%v reads=%d", got, err, calls)
	}
}

func TestCleanExactDuplicateControl(t *testing.T) {
	layout := layoutFixture(t, 4)
	first := committedMapping(t, 1, 0, 1)
	calls := 0
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, ftlmetadatareplayorder.Cursor{}, func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		calls++
		if calls == 1 {
			return first.page, nil
		}
		return erasedPage(), nil
	})
	if err != nil || len(got.Accepted) != 1 || calls != 5 {
		t.Fatalf("seed mapping: result=%#v err=%v reads=%d", got, err, calls)
	}
	initial, err := ftlmetadatareplayorder.RestoreValidatedFrame(first.frame)
	if err != nil {
		t.Fatal(err)
	}
	got, err = Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, initial, func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		return first.page, nil
	})
	if err != nil || got.Cursor != initial || len(got.Accepted) != 0 {
		t.Fatalf("exact duplicate was retained as new acceptance: result=%#v err=%v", got, err)
	}
}

func TestCleanAcceptedLeadRecordControl(t *testing.T) {
	layout := layoutFixture(t, 4)
	lead := committedLead(t, 1, 0)
	calls := 0
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, ftlmetadatareplayorder.Cursor{}, func(ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		calls++
		if calls == 1 {
			return lead.page, nil
		}
		return erasedPage(), nil
	})
	if err != nil || len(got.Accepted) != 1 || got.Accepted[0].Family != ftlcheckpointsuffixrecordslot.LeadEraseIntent || got.Accepted[0].Frame != lead.frame {
		t.Fatalf("accepted lead observation was dropped: result=%#v err=%v", got, err)
	}
}

func TestIndependentBoundedPhysicalOrderModel(t *testing.T) {
	layout := layoutFixture(t, 4)
	symbols := []symbol{
		{name: "erased", page: erasedPage(), state: ftlmappingrecordpage.Erased},
		{name: "spent", page: spentPage(t), state: ftlmappingrecordpage.Spent},
		committedLead(t, 1, 0),
		committedMapping(t, 2, 0, 2),
		committedMapping(t, 1, 3, 9),
		committedMapping(t, 4, 1, 4),
		committedIntent(t, 2),
	}
	checkedHistories, checkedSlots := 0, 0
	var visit func([]int, int)
	visit = func(history []int, remaining int) {
		if len(history) > 0 {
			reservation, err := layout.Reserve(ftlmetadatacheckpointlayout.BankB, frameBytes, 5)
			if err != nil {
				t.Fatal(err)
			}
			media := append([]int(nil), history...)
			for len(media) < len(reservation.Suffix) {
				media = append(media, 0)
			}
			model := suffixModel{}
			modelResult, modelErr, readCount := model.scan(media, symbols, reservation.Suffix)
			calls := 0
			got, gotErr := Scan(layout, ftlmetadatacheckpointlayout.BankB, frameBytes, ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
				if calls >= len(media) || slot != reservation.Suffix[calls] {
					t.Fatalf("history %v read out of order at %d: %v", history, calls, slot)
				}
				page := symbols[media[calls]].page
				calls++
				return page, nil
			})
			if gotErr != modelErr || !reflect.DeepEqual(got, modelResult) || calls != readCount {
				t.Fatalf("history=%v got=%#v/%v/%d model=%#v/%v/%d", history, got, gotErr, calls, modelResult, modelErr, readCount)
			}
			checkedHistories++
			checkedSlots += calls
		}
		if remaining == 0 {
			return
		}
		for index := range symbols {
			visit(append(append([]int(nil), history...), index), remaining-1)
		}
	}
	visit(nil, 4)
	if checkedHistories != 7+49+343+2401 || checkedSlots == 0 {
		t.Fatalf("checked histories=%d slots=%d", checkedHistories, checkedSlots)
	}
}

func FuzzScanMixedSuffix(f *testing.F) {
	f.Add([]byte{2, 3, 6, 0})
	f.Add([]byte{3, 6, 0, 0})
	f.Add([]byte{1, 2, 0, 0})
	f.Add([]byte{2, 0, 3, 0})
	f.Add([]byte{5, 2, 0, 0})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 4 {
			input = input[:4]
		}
		layout := layoutFixture(t, 4)
		reservation, err := layout.Reserve(ftlmetadatacheckpointlayout.BankA, frameBytes, 5)
		if err != nil {
			t.Fatal(err)
		}
		symbols := fuzzSymbols(t)
		media := make([]int, len(reservation.Suffix))
		for index := range media {
			if index < len(input) {
				media[index] = int(input[index] % byte(len(symbols)))
			}
		}
		modelResult, modelErr, readCount := (suffixModel{}).scan(media, symbols, reservation.Suffix)
		calls := 0
		got, gotErr := Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			if calls >= len(media) || slot != reservation.Suffix[calls] {
				t.Fatalf("read out of order at %d: %v", calls, slot)
			}
			page := symbols[media[calls]].page
			calls++
			return page, nil
		})
		if gotErr != modelErr || !reflect.DeepEqual(got, modelResult) || calls != readCount {
			t.Fatalf("input=%v got=%#v/%v/%d want=%#v/%v/%d", input, got, gotErr, calls, modelResult, modelErr, readCount)
		}
	})
}

func fuzzSymbols(t testing.TB) []symbol {
	t.Helper()
	return []symbol{
		{name: "erased", page: erasedPage(), state: ftlmappingrecordpage.Erased},
		{name: "spent", page: spentPage(t), state: ftlmappingrecordpage.Spent},
		committedLead(t, 1, 0),
		committedMapping(t, 2, 0, 2),
		committedMapping(t, 1, 3, 9),
		committedMapping(t, 4, 1, 4),
		committedIntent(t, 2),
	}
}

type suffixModel struct {
	result   Result
	sequence uint64
	last     [52]byte
	hasLast  bool
	seenHole bool
}

func (model suffixModel) scan(history []int, symbols []symbol, coordinates []ftlmetadatacheckpointlayout.Slot) (Result, error, int) {
	var reads int
	for index, selected := range history {
		item := symbols[selected]
		reads++
		if item.state == ftlmappingrecordpage.Erased {
			if model.seenHole {
				continue
			}
			model.seenHole = true
			model.result.Next = coordinates[index]
			model.result.HasNext = true
			continue
		}
		if item.state == ftlmappingrecordpage.Spent {
			if model.seenHole {
				return Result{}, ftlmetadataappendprefix.ErrAppendPosition, reads
			}
			continue
		}
		if model.seenHole {
			return Result{}, ftlmetadataappendprefix.ErrAppendPosition, reads
		}
		sequence := binary.LittleEndian.Uint64(item.frame[8:16])
		if sequence == 0 {
			return Result{}, ftlmetadatareplayorder.ErrShape, reads
		}
		if !model.hasLast {
			if sequence != 1 {
				return Result{}, ftlmetadatareplayorder.ErrGap, reads
			}
			model.sequence, model.last, model.hasLast = sequence, item.frame, true
			model.result.Cursor, _ = ftlmetadatareplayorder.RestoreValidatedFrame(item.frame)
			model.result.Accepted = append(model.result.Accepted, item.observation)
			continue
		}
		switch {
		case sequence == model.sequence:
			if item.frame == model.last {
				continue
			}
			return Result{}, ftlmetadatareplayorder.ErrConflict, reads
		case sequence < model.sequence:
			return Result{}, ftlmetadatareplayorder.ErrOlder, reads
		case model.sequence < ^uint64(0) && sequence == model.sequence+1:
			model.sequence, model.last = sequence, item.frame
			model.result.Cursor, _ = ftlmetadatareplayorder.RestoreValidatedFrame(item.frame)
			model.result.Accepted = append(model.result.Accepted, item.observation)
		default:
			return Result{}, ftlmetadatareplayorder.ErrGap, reads
		}
	}
	return model.result, nil, reads
}

func TestReadAndFormatErrorsAreExact(t *testing.T) {
	layout := layoutFixture(t, 4)
	reservation, err := layout.Reserve(ftlmetadatacheckpointlayout.BankA, frameBytes, 5)
	if err != nil {
		t.Fatal(err)
	}
	for failAt := 1; failAt <= 5; failAt++ {
		boom := errors.New("exact read sentinel")
		calls := 0
		got, readErr := Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, ftlmetadatareplayorder.Cursor{}, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
			if slot != reservation.Suffix[calls] {
				t.Fatalf("read %d at %v", calls, slot)
			}
			calls++
			if calls == failAt {
				return nandpageprogramcuts.PageState{}, boom
			}
			return erasedPage(), nil
		})
		if readErr != boom || !reflect.DeepEqual(got, Result{}) || calls != failAt {
			t.Fatalf("read %d: %#v/%v/%d", failAt, got, readErr, calls)
		}
	}
}

func TestMaxRankDuplicateAndNoWrap(t *testing.T) {
	layout := layoutFixture(t, 4)
	reservation, _ := layout.Reserve(ftlmetadatacheckpointlayout.BankA, frameBytes, 5)
	maxFrame := decodeFrame(t, goldenFTLRMaximum)
	maxCursor, err := ftlmetadatareplayorder.RestoreValidatedFrame(maxFrame)
	if err != nil {
		t.Fatal(err)
	}
	page := committedPage(maxFrame)
	calls := 0
	got, err := Scan(layout, ftlmetadatacheckpointlayout.BankA, frameBytes, maxCursor, func(slot ftlmetadatacheckpointlayout.Slot) (nandpageprogramcuts.PageState, error) {
		if slot != reservation.Suffix[calls] {
			t.Fatalf("max duplicate read order at %d", calls)
		}
		calls++
		if calls == 1 {
			return page, nil
		}
		return erasedPage(), nil
	})
	if err != nil || got.Cursor != maxCursor || len(got.Accepted) != 0 || !got.HasNext || got.Next != reservation.Suffix[1] || calls != 5 {
		t.Fatalf("max duplicate scan=%#v err=%v calls=%d", got, err, calls)
	}
	if next, err := got.Cursor.NextSequence(); next != 0 || err != ftlmetadatareplayorder.ErrSequenceExhausted {
		t.Fatalf("max successor=%d/%v", next, err)
	}
}
