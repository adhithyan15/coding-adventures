package ftlcheckpointmixedpublish

import (
	"bytes"
	"encoding/hex"
	"encoding/json"
	"errors"
	"fmt"
	"os"
	"reflect"
	"testing"

	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointbankpublish "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publish"
	ftlcheckpointmixedbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-mixed-bank-reader"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatamixedcheckpoint "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-mixed-checkpoint"
	ftlpageprogram "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

var errInjected = errors.New("mixed publisher injected refusal")

type goldenSet struct {
	Version int `json:"version"`
	Frames  []struct {
		Name     string `json:"name"`
		FrameHex string `json:"frame_hex"`
	} `json:"frames"`
}

func goldenFrames(t testing.TB) map[string][]byte {
	t.Helper()
	data, err := os.ReadFile("testdata/golden.json")
	if err != nil {
		t.Fatal(err)
	}
	var set goldenSet
	if err := json.Unmarshal(data, &set); err != nil {
		t.Fatal(err)
	}
	if set.Version != 1 {
		t.Fatalf("golden fixture version=%d", set.Version)
	}
	frames := make(map[string][]byte, len(set.Frames))
	for _, entry := range set.Frames {
		frame, err := hex.DecodeString(entry.FrameHex)
		if err != nil {
			t.Fatal(err)
		}
		frames[entry.Name] = frame
	}
	return frames
}

func areaForMixed(t testing.TB, pagesPerBlock int64) ftlcheckpointlayout.Layout {
	t.Helper()
	metadata, err := ftlmetadatalayout.New(4, pagesPerBlock, []int64{0, 1})
	if err != nil {
		t.Fatal(err)
	}
	area, err := ftlcheckpointlayout.New(metadata, []int64{0}, []int64{1})
	if err != nil {
		t.Fatal(err)
	}
	return area
}

type media map[ftlcheckpointlayout.Slot]ftlpageprogram.PageState

func erasedPage() ftlpageprogram.PageState {
	return ftlpageprogram.PageState{Bytes: bytes.Repeat([]byte{0xff}, 53)}
}

func (m media) read(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
	page, ok := m[slot]
	if !ok {
		return erasedPage(), nil
	}
	page.Bytes = append([]byte(nil), page.Bytes...)
	return page, nil
}

func (m media) program(slot ftlcheckpointlayout.Slot, payload [53]byte, cut ftlpageprogram.Cut) (bool, error) {
	before, ok := m[slot]
	if !ok {
		before = erasedPage()
	}
	outcome, err := ftlpageprogram.Apply(53, before, payload[:], cut)
	if err != nil {
		return false, err
	}
	m[slot] = outcome.State
	return outcome.Acknowledged, nil
}

func planFor(t testing.TB, area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, frame []byte, suffix int64, predecessor ftlcheckpointbankpublicationplan.Predecessor) ftlcheckpointbankpublicationplan.Plan {
	t.Helper()
	decoded, err := ftlmetadatamixedcheckpoint.Decode(frame)
	if err != nil {
		t.Fatal(err)
	}
	plan, err := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, bank, generation, frame, decoded.MixedSequence, suffix, predecessor)
	if err != nil {
		t.Fatal(err)
	}
	return plan
}

func allReserved(t testing.TB, area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, frame []byte, suffix int64) []ftlcheckpointlayout.Slot {
	t.Helper()
	capacity, err := area.SuffixCapacity(bank, int64(len(frame)))
	if err != nil {
		t.Fatal(err)
	}
	reservation, err := area.Reserve(bank, int64(len(frame)), capacity)
	if err != nil {
		t.Fatal(err)
	}
	if suffix > int64(len(reservation.Suffix)) {
		t.Fatalf("fixture suffix %d exceeds capacity %d", suffix, len(reservation.Suffix))
	}
	slots := append([]ftlcheckpointlayout.Slot(nil), reservation.Fragments...)
	slots = append(slots, reservation.Authority)
	slots = append(slots, reservation.Suffix...)
	return slots
}

func TestPublishSuccessorMixedV1AndV2BothBanksReadBack(t *testing.T) {
	frames := goldenFrames(t)
	fixtureNames := []string{"legacy-empty", "legacy-one-owner-max-sequence", "lead-empty-owners-bank-a", "lead-maximum-64-owner-frame"}
	for _, name := range fixtureNames {
		frame := frames[name]
		decoded, err := ftlmetadatamixedcheckpoint.Decode(frame)
		if err != nil {
			t.Fatalf("fixture %s: %v", name, err)
		}
		for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
			t.Run(fmt.Sprintf("%s-bank-%d", name, bank), func(t *testing.T) {
				area := areaForMixed(t, 32)
				predecessor := ftlcheckpointbankpublicationplan.Predecessor{Generation: 8, LeadErases: 17}
				wantPlan, err := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, bank, 9, frame, decoded.MixedSequence, 2, predecessor)
				if err != nil {
					t.Fatal(err)
				}
				pages := make(media)
				var reads, writes []ftlcheckpointlayout.Slot
				receipt, err := PublishSuccessor(area, bank, 9, frame, 2, predecessor,
					func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
						reads = append(reads, slot)
						return pages.read(slot)
					},
					func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
						writes = append(writes, slot)
						return pages.program(slot, payload, ftlpageprogram.Cut{Kind: ftlpageprogram.Complete})
					})
				if err != nil || receipt != (ftlcheckpointbankpublish.Receipt{Attempted: len(wantPlan.Writes), Acknowledged: len(wantPlan.Writes)}) {
					t.Fatalf("receipt=%#v err=%v", receipt, err)
				}
				if !reflect.DeepEqual(reads, allReserved(t, area, bank, frame, 2)) {
					t.Fatalf("preflight trace=%v", reads)
				}
				wantWrites := make([]ftlcheckpointlayout.Slot, len(wantPlan.Writes))
				for i, write := range wantPlan.Writes {
					wantWrites[i] = write.Slot
				}
				if !reflect.DeepEqual(writes, wantWrites) {
					t.Fatalf("write trace=%v want=%v", writes, wantWrites)
				}
				candidate, found, err := ftlcheckpointmixedbankreader.Read(area, bank, pages.read)
				if err != nil || !found || candidate.Authority.Generation != 9 || candidate.Authority.MixedSequence != decoded.MixedSequence || candidate.PredecessorGeneration != predecessor.Generation || candidate.PredecessorLeadErases != predecessor.LeadErases || !reflect.DeepEqual(candidate.Checkpoint, decoded) {
					t.Fatalf("mixed readback=%#v found=%v err=%v want checkpoint=%#v", candidate, found, err, decoded)
				}
			})
		}
	}
}

func TestPublishSuccessorDecodesBeforePublicationArguments(t *testing.T) {
	frames := goldenFrames(t)
	for _, tc := range []struct {
		name  string
		frame []byte
		want  error
	}{
		{name: "unknown version", frame: func() []byte { b := append([]byte(nil), frames["legacy-empty"]...); b[4] = 7; return b }(), want: ftlcheckpointrecord.ErrVersion},
		{name: "bad v2 crc", frame: func() []byte {
			b := append([]byte(nil), frames["lead-empty-owners-bank-a"]...)
			b[len(b)-1] ^= 1
			return b
		}(), want: ftlcheckpointrecord.ErrChecksum},
	} {
		t.Run(tc.name, func(t *testing.T) {
			area := areaForMixed(t, 8)
			var reads, programs int
			occupied := erasedPage()
			occupied.Programmed = true
			receipt, err := PublishSuccessor(area, ftlcheckpointlayout.Bank(7), 9, tc.frame, -1, ftlcheckpointbankpublicationplan.Predecessor{},
				func(ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) { reads++; return occupied, nil },
				func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { programs++; return true, nil })
			if receipt != (ftlcheckpointbankpublish.Receipt{}) || err != tc.want || reads != 0 || programs != 0 {
				t.Fatalf("receipt=%#v err=%v reads=%d programs=%d want=%v", receipt, err, reads, programs, tc.want)
			}
		})
	}
}

func TestPublishSuccessorBadCRCPrecedesNilCallbacks(t *testing.T) {
	frame := append([]byte(nil), goldenFrames(t)["lead-empty-owners-bank-a"]...)
	frame[len(frame)-1] ^= 1
	receipt, err := PublishSuccessor(areaForMixed(t, 8), ftlcheckpointlayout.BankA, 9, frame, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8}, nil, nil)
	if receipt != (ftlcheckpointbankpublish.Receipt{}) || err != ftlcheckpointrecord.ErrChecksum {
		t.Fatalf("bad CRC must precede nil callbacks: receipt=%#v err=%v", receipt, err)
	}
}

func TestPublishSuccessorMixedPreflightReadAndProgramRefusals(t *testing.T) {
	frame := goldenFrames(t)["lead-empty-owners-bank-a"]
	area := areaForMixed(t, 8)
	bank := ftlcheckpointlayout.BankA
	all := allReserved(t, area, bank, frame, 1)
	for index, badSlot := range all {
		t.Run(fmt.Sprintf("read-%d", index), func(t *testing.T) {
			var trace []ftlcheckpointlayout.Slot
			programs := 0
			receipt, err := PublishSuccessor(area, bank, 9, frame, 1, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8},
				func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
					trace = append(trace, slot)
					if slot == badSlot {
						return ftlpageprogram.PageState{}, errInjected
					}
					return erasedPage(), nil
				},
				func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { programs++; return true, nil })
			if receipt != (ftlcheckpointbankpublish.Receipt{}) || err != errInjected || programs != 0 || !reflect.DeepEqual(trace, all[:index+1]) {
				t.Fatalf("read refusal=%#v %v programs=%d trace=%v", receipt, err, programs, trace)
			}
		})
		t.Run(fmt.Sprintf("dirty-%d", index), func(t *testing.T) {
			var trace []ftlcheckpointlayout.Slot
			programs := 0
			dirty := erasedPage()
			dirty.Programmed = true
			receipt, err := PublishSuccessor(area, bank, 9, frame, 1, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8},
				func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
					trace = append(trace, slot)
					if slot == badSlot {
						return dirty, nil
					}
					return erasedPage(), nil
				},
				func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { programs++; return true, nil })
			if receipt != (ftlcheckpointbankpublish.Receipt{}) || err != ftlcheckpointbankpublish.ErrBankNotErased || programs != 0 || !reflect.DeepEqual(trace, all[:index+1]) {
				t.Fatalf("dirty refusal=%#v %v programs=%d trace=%v", receipt, err, programs, trace)
			}
		})
	}
	plan := planFor(t, area, bank, 9, frame, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8})
	for failedAt := range plan.Writes {
		t.Run(fmt.Sprintf("program-%d", failedAt), func(t *testing.T) {
			calls := 0
			receipt, err := PublishSuccessor(area, bank, 9, frame, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8},
				func(ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) { return erasedPage(), nil },
				func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) {
					current := calls
					calls++
					if current == failedAt {
						return false, errInjected
					}
					return true, nil
				})
			if receipt != (ftlcheckpointbankpublish.Receipt{Attempted: failedAt + 1, Acknowledged: failedAt}) || err != errInjected || calls != failedAt+1 {
				t.Fatalf("program refusal=%#v %v calls=%d", receipt, err, calls)
			}
		})
	}
}

func TestPublishSuccessorAuthorityLostAckRemainsReadable(t *testing.T) {
	frames := goldenFrames(t)
	for _, name := range []string{"legacy-one-owner-max-sequence", "lead-empty-owners-bank-a"} {
		for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
			t.Run(fmt.Sprintf("%s-bank-%d", name, bank), func(t *testing.T) {
				frame := frames[name]
				area := areaForMixed(t, 16)
				predecessor := ftlcheckpointbankpublicationplan.Predecessor{Generation: 8, LeadErases: 4}
				plan := planFor(t, area, bank, 9, frame, 0, predecessor)
				pages := make(media)
				calls := 0
				receipt, err := PublishSuccessor(area, bank, 9, frame, 0, predecessor, pages.read,
					func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
						cut := ftlpageprogram.Cut{Kind: ftlpageprogram.Complete}
						if calls == len(plan.Writes)-1 {
							cut = ftlpageprogram.Cut{Kind: ftlpageprogram.AfterMedia}
						}
						calls++
						return pages.program(slot, payload, cut)
					})
				if err != ftlcheckpointbankpublish.ErrProgramUnacknowledged || receipt != (ftlcheckpointbankpublish.Receipt{Attempted: len(plan.Writes), Acknowledged: len(plan.Writes) - 1}) {
					t.Fatalf("lost-ack receipt=%#v err=%v", receipt, err)
				}
				candidate, found, readErr := ftlcheckpointmixedbankreader.Read(area, bank, pages.read)
				decoded, decodeErr := ftlmetadatamixedcheckpoint.Decode(frame)
				if decodeErr != nil || readErr != nil || !found || candidate.Authority.Generation != 9 || !reflect.DeepEqual(candidate.Checkpoint, decoded) {
					t.Fatalf("durable lost-ack candidate=%#v found=%v err=%v", candidate, found, readErr)
				}
			})
		}
	}
}

func TestPublishSuccessorSpentFragmentRemainsUnpublished(t *testing.T) {
	frames := goldenFrames(t)
	for _, name := range []string{"legacy-empty", "lead-empty-owners-bank-a"} {
		for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
			t.Run(fmt.Sprintf("%s-bank-%d", name, bank), func(t *testing.T) {
				frame := frames[name]
				area := areaForMixed(t, 16)
				pages := make(media)
				calls := 0
				receipt, err := PublishSuccessor(area, bank, 9, frame, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8}, pages.read,
					func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
						cut := ftlpageprogram.Cut{Kind: ftlpageprogram.Complete}
						if calls == 0 {
							cut = ftlpageprogram.Cut{Kind: ftlpageprogram.AfterPrefix, PrefixBytes: 1}
						}
						calls++
						return pages.program(slot, payload, cut)
					})
				if err != ftlcheckpointbankpublish.ErrProgramUnacknowledged || receipt != (ftlcheckpointbankpublish.Receipt{Attempted: 1}) || calls != 1 {
					t.Fatalf("spent-fragment receipt=%#v err=%v calls=%d", receipt, err, calls)
				}
				candidate, found, readErr := ftlcheckpointmixedbankreader.Read(area, bank, pages.read)
				if readErr != nil || found || !reflect.DeepEqual(candidate, ftlcheckpointmixedbankreader.Candidate{}) {
					t.Fatalf("spent first fragment readback=%#v found=%v err=%v", candidate, found, readErr)
				}
			})
		}
	}
}

func TestCleanPublishSuccessorCodecAdmissionControl(t *testing.T) {
	frames := goldenFrames(t)
	invalid := append([]byte(nil), frames["legacy-empty"]...)
	invalid[4] = 7
	reads := 0
	receipt, err := PublishSuccessor(areaForMixed(t, 8), ftlcheckpointlayout.BankA, 9, invalid, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8},
		func(ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) { reads++; return erasedPage(), nil },
		func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { return true, nil })
	if receipt != (ftlcheckpointbankpublish.Receipt{}) || err != ftlcheckpointrecord.ErrVersion || reads != 0 {
		t.Fatalf("invalid frame got receipt=%#v err=%v reads=%d", receipt, err, reads)
	}
}

func TestCleanPublishSuccessorForwardsExactSequenceControl(t *testing.T) {
	frame := goldenFrames(t)["lead-empty-owners-bank-a"]
	area := areaForMixed(t, 8)
	decoded, err := ftlmetadatamixedcheckpoint.Decode(frame)
	if err != nil {
		t.Fatal(err)
	}
	pages := make(media)
	plan, err := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, ftlcheckpointlayout.BankA, 9, frame, decoded.MixedSequence, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8})
	if err != nil {
		t.Fatal(err)
	}
	calls := 0
	receipt, err := PublishSuccessor(area, ftlcheckpointlayout.BankA, 9, frame, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8}, pages.read,
		func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
			calls++
			return pages.program(slot, payload, ftlpageprogram.Cut{Kind: ftlpageprogram.Complete})
		})
	if err != nil || receipt != (ftlcheckpointbankpublish.Receipt{Attempted: len(plan.Writes), Acknowledged: len(plan.Writes)}) {
		t.Fatalf("publish=%#v %v", receipt, err)
	}
	candidate, found, err := ftlcheckpointmixedbankreader.Read(area, ftlcheckpointlayout.BankA, pages.read)
	if err != nil || !found || candidate.Authority.MixedSequence != decoded.MixedSequence {
		t.Fatalf("readback=%#v %v %v after %d calls", candidate, found, err, calls)
	}
}

func FuzzPublishSuccessor(f *testing.F) {
	frames := goldenFrames(f)
	for _, name := range []string{"legacy-empty", "legacy-one-owner-max-sequence", "lead-empty-owners-bank-a", "lead-maximum-64-owner-frame"} {
		f.Add(frames[name], byte(len(name)), byte(0), byte(0))
		mutated := append([]byte(nil), frames[name]...)
		mutated[len(mutated)-1] ^= 0x80
		f.Add(mutated, byte(len(name)), byte(1), byte(1))
	}
	f.Fuzz(func(t *testing.T, input []byte, bankByte, cutByte, prefix byte) {
		if len(input) > ftlcheckpointrecord.MaxFrameSize {
			return
		}
		bank := ftlcheckpointlayout.Bank(bankByte % 2)
		area := areaForMixed(t, 32)
		decoded, decodeErr := ftlmetadatamixedcheckpoint.Decode(input)
		if decodeErr != nil {
			receipt, err := PublishSuccessor(area, bank, 9, input, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8}, nil, nil)
			if receipt != (ftlcheckpointbankpublish.Receipt{}) || err != decodeErr {
				t.Fatalf("codec refusal changed: %#v %v want %v", receipt, err, decodeErr)
			}
			return
		}
		pages := make(media)
		calls := 0
		cut := ftlpageprogram.Cut{Kind: ftlpageprogram.Complete}
		switch cutByte % 4 {
		case 0:
			cut = ftlpageprogram.Cut{Kind: ftlpageprogram.BeforeAccept}
		case 1:
			cut = ftlpageprogram.Cut{Kind: ftlpageprogram.AfterPrefix, PrefixBytes: int(prefix % 53)}
		case 2:
			cut = ftlpageprogram.Cut{Kind: ftlpageprogram.AfterMedia}
		}
		plan, planErr := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, bank, 9, input, decoded.MixedSequence, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8})
		if planErr != nil {
			t.Fatal(planErr)
		}
		receipt, err := PublishSuccessor(area, bank, 9, input, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8}, pages.read,
			func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
				selected := ftlpageprogram.Cut{Kind: ftlpageprogram.Complete}
				if calls == 0 {
					selected = cut
				}
				calls++
				return pages.program(slot, payload, selected)
			})
		if cutByte%4 == 3 {
			if err != nil || receipt != (ftlcheckpointbankpublish.Receipt{Attempted: len(plan.Writes), Acknowledged: len(plan.Writes)}) {
				t.Fatalf("complete result=%#v %v", receipt, err)
			}
			return
		}
		if err != ftlcheckpointbankpublish.ErrProgramUnacknowledged || receipt != (ftlcheckpointbankpublish.Receipt{Attempted: 1}) {
			t.Fatalf("cut result=%#v %v", receipt, err)
		}
	})
}
