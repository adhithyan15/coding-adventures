package ftlcheckpointbankpublish

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-mount"
	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	ftlpageprogram "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

var errInjected = errors.New("injected callback failure")

func testArea(t testing.TB, pagesPerBlock int64) ftlcheckpointlayout.Layout {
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

func emptySnapshot() ftlcheckpointrecord.Record {
	return ftlcheckpointrecord.Record{LogicalPages: 2, PhysicalPages: 4}
}

func erasedPage() ftlpageprogram.PageState {
	return ftlpageprogram.PageState{Bytes: bytes.Repeat([]byte{0xff}, ftlcheckpointauthoritypage.SlotSize)}
}

type media map[ftlcheckpointlayout.Slot]ftlpageprogram.PageState

func (pages media) read(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
	state, ok := pages[slot]
	if !ok {
		return erasedPage(), nil
	}
	state.Bytes = append([]byte(nil), state.Bytes...)
	return state, nil
}

func (pages media) program(slot ftlcheckpointlayout.Slot, payload [53]byte, cut ftlpageprogram.Cut) (bool, error) {
	before, ok := pages[slot]
	if !ok {
		before = erasedPage()
	}
	outcome, err := ftlpageprogram.Apply(ftlcheckpointauthoritypage.SlotSize, before, payload[:], cut)
	if err != nil {
		return false, err
	}
	pages[slot] = outcome.State
	return outcome.Acknowledged, nil
}

func allBankSlots(t testing.TB, area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, frameBytes int64) []ftlcheckpointlayout.Slot {
	t.Helper()
	capacity, err := area.SuffixCapacity(bank, frameBytes)
	if err != nil {
		t.Fatal(err)
	}
	reservation, err := area.Reserve(bank, frameBytes, capacity)
	if err != nil {
		t.Fatal(err)
	}
	slots := append([]ftlcheckpointlayout.Slot(nil), reservation.Fragments...)
	slots = append(slots, reservation.Authority)
	slots = append(slots, reservation.Suffix...)
	return slots
}

func TestPublishesBothBanksAfterReadingWholeBank(t *testing.T) {
	for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		t.Run(fmt.Sprintf("bank-%d", bank), func(t *testing.T) {
			area := testArea(t, 8)
			plan, err := ftlcheckpointbankpublicationplan.Compose(area, bank, 3, emptySnapshot(), 0)
			if err != nil {
				t.Fatal(err)
			}
			wantReads := allBankSlots(t, area, bank, 16)
			pages := make(media)
			var reads []ftlcheckpointlayout.Slot
			var writes []ftlcheckpointlayout.Slot
			read := func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
				reads = append(reads, slot)
				return pages.read(slot)
			}
			program := func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
				writes = append(writes, slot)
				return pages.program(slot, payload, ftlpageprogram.Cut{Kind: ftlpageprogram.Complete})
			}
			receipt, err := Publish(area, bank, 3, emptySnapshot(), 0, read, program)
			if err != nil || receipt != (Receipt{Attempted: len(plan.Writes), Acknowledged: len(plan.Writes)}) {
				t.Fatalf("Publish receipt=%#v err=%v", receipt, err)
			}
			if !reflect.DeepEqual(reads, wantReads) {
				t.Fatalf("preflight reads=%v want every bank slot %v", reads, wantReads)
			}
			wantWrites := make([]ftlcheckpointlayout.Slot, len(plan.Writes))
			for i, write := range plan.Writes {
				wantWrites[i] = write.Slot
			}
			if !reflect.DeepEqual(writes, wantWrites) {
				t.Fatalf("program trace=%v want %v", writes, wantWrites)
			}
			mounted, err := ftlcheckpointbankmount.Mount(area, pages.read)
			if err != nil || mounted.Authority.Bank != uint8(bank) || mounted.Authority.Generation != 3 {
				t.Fatalf("mounted bank=%d generation=%d err=%v", mounted.Authority.Bank, mounted.Authority.Generation, err)
			}
		})
	}
}

func TestPreflightScansPastRequestedSuffixAndClassifiesEveryPage(t *testing.T) {
	area := testArea(t, 8)
	for _, tc := range []struct {
		name  string
		state ftlpageprogram.PageState
		want  error
	}{
		{"programmed all ones is spent", ftlpageprogram.PageState{Bytes: bytes.Repeat([]byte{0xff}, 53), Programmed: true}, ErrBankNotErased},
		{"committed envelope", func() ftlpageprogram.PageState {
			b := bytes.Repeat([]byte{0xff}, 53)
			b[52] = 0
			return ftlpageprogram.PageState{Bytes: b, Programmed: true}
		}(), ErrBankNotErased},
		{"malformed envelope", func() ftlpageprogram.PageState {
			b := bytes.Repeat([]byte{0xff}, 53)
			b[52] = 0x7e
			return ftlpageprogram.PageState{Bytes: b, Programmed: true}
		}(), ftlmappingrecordpage.ErrCommitMarker},
		{"wrong page width", ftlpageprogram.PageState{Bytes: bytes.Repeat([]byte{0xff}, 52), Programmed: true}, ftlpageprogram.ErrInvalidPageState},
		{"unprogrammed changed bytes", func() ftlpageprogram.PageState {
			b := bytes.Repeat([]byte{0xff}, 53)
			b[0] = 0
			return ftlpageprogram.PageState{Bytes: b}
		}(), ftlpageprogram.ErrInvalidPageState},
	} {
		t.Run(tc.name, func(t *testing.T) {
			pages := make(media)
			pages[ftlcheckpointlayout.Slot{Block: 0, Page: 7}] = tc.state
			var reads []ftlcheckpointlayout.Slot
			programs := 0
			receipt, err := Publish(area, ftlcheckpointlayout.BankA, 1, emptySnapshot(), 0,
				func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
					reads = append(reads, slot)
					return pages.read(slot)
				},
				func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { programs++; return true, nil },
			)
			if !reflect.DeepEqual(receipt, Receipt{}) || err != tc.want || programs != 0 {
				t.Fatalf("Publish receipt=%#v err=%v programs=%d", receipt, err, programs)
			}
			want := allBankSlots(t, area, ftlcheckpointlayout.BankA, 16)
			if tc.name == "malformed envelope" {
				want = want[:8]
			}
			if !reflect.DeepEqual(reads, want) {
				t.Fatalf("read trace=%v want %v", reads, want)
			}
		})
	}
}

func TestReadFailuresAndEarlierPageRefusalsStopInPhysicalOrder(t *testing.T) {
	area := testArea(t, 8)
	all := allBankSlots(t, area, ftlcheckpointlayout.BankA, 16)
	for _, index := range []int{0, 1, len(all) - 1} {
		t.Run(fmt.Sprintf("read-fault-%d", index), func(t *testing.T) {
			var trace []ftlcheckpointlayout.Slot
			errorAt := all[index]
			receipt, err := Publish(area, ftlcheckpointlayout.BankA, 1, emptySnapshot(), 0,
				func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
					trace = append(trace, slot)
					if slot == errorAt {
						return ftlpageprogram.PageState{}, errInjected
					}
					return erasedPage(), nil
				},
				func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) {
					t.Fatal("program after read refusal")
					return false, nil
				},
			)
			if !reflect.DeepEqual(receipt, Receipt{}) || err != errInjected || len(trace) != index+1 || !reflect.DeepEqual(trace, all[:index+1]) {
				t.Fatalf("receipt=%#v err=%v trace=%v", receipt, err, trace)
			}
		})
	}
	var trace []ftlcheckpointlayout.Slot
	bad := bytes.Repeat([]byte{0xff}, 53)
	bad[52] = 0x7e
	receipt, err := Publish(area, ftlcheckpointlayout.BankA, 1, emptySnapshot(), 0,
		func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
			trace = append(trace, slot)
			if slot == all[2] {
				return ftlpageprogram.PageState{Bytes: bad, Programmed: true}, nil
			}
			if slot == all[5] {
				return ftlpageprogram.PageState{}, errInjected
			}
			return erasedPage(), nil
		},
		func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) {
			t.Fatal("program after earlier malformed page")
			return false, nil
		},
	)
	if !reflect.DeepEqual(receipt, Receipt{}) || err != ftlmappingrecordpage.ErrCommitMarker || !reflect.DeepEqual(trace, all[:3]) {
		t.Fatalf("first refusal receipt=%#v err=%v trace=%v", receipt, err, trace)
	}
}

func TestComposeAndCallbackPrecedence(t *testing.T) {
	area := testArea(t, 8)
	bad := ftlcheckpointrecord.Record{LogicalPages: 0, PhysicalPages: 4}
	if receipt, err := Publish(area, ftlcheckpointlayout.BankA, 0, bad, -1, nil, nil); !reflect.DeepEqual(receipt, Receipt{}) || err != ftlpagemap.ErrInvalidGeometry {
		t.Fatalf("compose refusal=%#v %v", receipt, err)
	}
	if receipt, err := Publish(area, ftlcheckpointlayout.Bank(7), 0, emptySnapshot(), -1, nil, nil); !reflect.DeepEqual(receipt, Receipt{}) || err != ftlcheckpointlayout.ErrInvalidBank {
		t.Fatalf("reservation before callbacks=%#v %v", receipt, err)
	}
	if receipt, err := Publish(area, ftlcheckpointlayout.BankA, 1, emptySnapshot(), 0, nil, nil); !reflect.DeepEqual(receipt, Receipt{}) || err != ErrNilReader {
		t.Fatalf("nil reader=%#v %v", receipt, err)
	}
	if receipt, err := Publish(area, ftlcheckpointlayout.BankA, 1, emptySnapshot(), 0, func(ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) { return erasedPage(), nil }, nil); !reflect.DeepEqual(receipt, Receipt{}) || err != ErrNilProgram {
		t.Fatalf("nil program=%#v %v", receipt, err)
	}
}

func TestProgramReceiptStopsAtErrorsAndLostAcknowledgements(t *testing.T) {
	area := testArea(t, 8)
	plan, err := ftlcheckpointbankpublicationplan.Compose(area, ftlcheckpointlayout.BankA, 1, emptySnapshot(), 0)
	if err != nil {
		t.Fatal(err)
	}
	for _, tc := range []struct {
		name     string
		failAt   int
		ack      bool
		callback error
		want     Receipt
		wantErr  error
	}{
		{"first error", 0, false, errInjected, Receipt{Attempted: 1}, errInjected},
		{"first lost ack", 0, false, nil, Receipt{Attempted: 1}, ErrProgramUnacknowledged},
		{"authority error after fragment ack", 1, false, errInjected, Receipt{Attempted: 2, Acknowledged: 1}, errInjected},
		{"authority lost ack", 1, false, nil, Receipt{Attempted: 2, Acknowledged: 1}, ErrProgramUnacknowledged},
		{"error beats returned ack", 0, true, errInjected, Receipt{Attempted: 1}, errInjected},
	} {
		t.Run(tc.name, func(t *testing.T) {
			reads := 0
			calls := 0
			receipt, err := Publish(area, ftlcheckpointlayout.BankA, 1, emptySnapshot(), 0,
				func(ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) { reads++; return erasedPage(), nil },
				func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
					if reads != 8 {
						t.Fatal("program started before full bank scan")
					}
					if slot != plan.Writes[calls].Slot || payload != plan.Writes[calls].Payload {
						t.Fatalf("program[%d]=%v %x", calls, slot, payload)
					}
					calls++
					if calls-1 == tc.failAt {
						return tc.ack, tc.callback
					}
					return true, nil
				},
			)
			if receipt != tc.want || err != tc.wantErr || calls != tc.failAt+1 {
				t.Fatalf("receipt=%#v err=%v calls=%d want %#v %v %d", receipt, err, calls, tc.want, tc.wantErr, tc.failAt+1)
			}
		})
	}
}

func TestCleanPreflightBeforeProgramControl(t *testing.T) {
	area := testArea(t, 8)
	occupied := bytes.Repeat([]byte{0xff}, 53)
	occupied[52] = 0
	reads, programs := 0, 0
	receipt, err := Publish(area, ftlcheckpointlayout.BankA, 1, emptySnapshot(), 0,
		func(ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
			reads++
			return ftlpageprogram.PageState{Bytes: occupied, Programmed: true}, nil
		},
		func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { programs++; return true, nil },
	)
	if !reflect.DeepEqual(receipt, Receipt{}) || err != ErrBankNotErased || reads != 1 || programs != 0 {
		t.Fatalf("programmed before complete bank scan: receipt=%#v err=%v reads=%d programs=%d", receipt, err, reads, programs)
	}
}

func TestCleanLostAckStopsControl(t *testing.T) {
	area := testArea(t, 8)
	reads, calls := 0, 0
	receipt, err := Publish(area, ftlcheckpointlayout.BankA, 1, emptySnapshot(), 0,
		func(ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) { reads++; return erasedPage(), nil },
		func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { calls++; return false, nil },
	)
	if receipt != (Receipt{Attempted: 1}) || err != ErrProgramUnacknowledged || reads != 8 || calls != 1 {
		t.Fatalf("advanced after lost ack: receipt=%#v err=%v reads=%d calls=%d", receipt, err, reads, calls)
	}
}

func TestActualCutImagesMountOldOrNewBank(t *testing.T) {
	area := testArea(t, 8)
	initial := make(media)
	_, err := Publish(area, ftlcheckpointlayout.BankA, 1, emptySnapshot(), 0, initial.read,
		func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
			return initial.program(slot, payload, ftlpageprogram.Cut{Kind: ftlpageprogram.Complete})
		})
	if err != nil {
		t.Fatal(err)
	}
	targetPlan, err := ftlcheckpointbankpublicationplan.Compose(area, ftlcheckpointlayout.BankB, 2, emptySnapshot(), 0)
	if err != nil {
		t.Fatal(err)
	}
	cuts := []ftlpageprogram.Cut{{Kind: ftlpageprogram.BeforeAccept}, {Kind: ftlpageprogram.AfterMedia}, {Kind: ftlpageprogram.Complete}}
	for prefix := 0; prefix < 53; prefix++ {
		cuts = append(cuts, ftlpageprogram.Cut{Kind: ftlpageprogram.AfterPrefix, PrefixBytes: prefix})
	}
	for writeIndex := range targetPlan.Writes {
		for _, cut := range cuts {
			t.Run(fmt.Sprintf("write-%d-cut-%d-prefix-%d", writeIndex, cut.Kind, cut.PrefixBytes), func(t *testing.T) {
				pages := make(media)
				for slot, state := range initial {
					state.Bytes = append([]byte(nil), state.Bytes...)
					pages[slot] = state
				}
				programIndex := 0
				receipt, publishErr := Publish(area, ftlcheckpointlayout.BankB, 2, emptySnapshot(), 0, pages.read,
					func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
						selected := ftlpageprogram.Cut{Kind: ftlpageprogram.Complete}
						if programIndex == writeIndex {
							selected = cut
						}
						programIndex++
						return pages.program(slot, payload, selected)
					},
				)
				if cut.Kind == ftlpageprogram.Complete {
					if publishErr != nil || receipt != (Receipt{Attempted: len(targetPlan.Writes), Acknowledged: len(targetPlan.Writes)}) {
						t.Fatalf("complete publish receipt=%#v err=%v", receipt, publishErr)
					}
				} else if publishErr != ErrProgramUnacknowledged || receipt.Attempted != writeIndex+1 {
					t.Fatalf("cut publish receipt=%#v err=%v", receipt, publishErr)
				}
				mounted, mountErr := ftlcheckpointbankmount.Mount(area, pages.read)
				if mountErr != nil {
					t.Fatalf("mount interrupted image: %v", mountErr)
				}
				wantGeneration := uint64(1)
				if cut.Kind == ftlpageprogram.Complete || (writeIndex == 1 && cut.Kind == ftlpageprogram.AfterMedia) {
					wantGeneration = 2
				}
				if mounted.Authority.Generation != wantGeneration {
					t.Fatalf("mounted generation=%d want=%d", mounted.Authority.Generation, wantGeneration)
				}
			})
		}
	}
}

func FuzzPublishPreflight(f *testing.F) {
	f.Add(byte(0), byte(0), false, false)
	f.Add(byte(1), byte(7), true, false)
	f.Add(byte(0), byte(4), true, true)
	f.Fuzz(func(t *testing.T, bankByte, pageByte byte, programmed, badMarker bool) {
		area := testArea(t, 8)
		bank := ftlcheckpointlayout.Bank(bankByte % 2)
		pages := make(media)
		if programmed {
			b := bytes.Repeat([]byte{0xff}, 53)
			if badMarker {
				b[52] = 0x7e
			} else {
				b[52] = 0
			}
			block := int64(bank)
			pages[ftlcheckpointlayout.Slot{Block: block, Page: int64(pageByte % 8)}] = ftlpageprogram.PageState{Bytes: b, Programmed: true}
		}
		calls := 0
		receipt, err := Publish(area, bank, 1, emptySnapshot(), 0, pages.read,
			func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { calls++; return true, nil })
		if err != nil && (receipt != (Receipt{}) || calls != 0) {
			t.Fatalf("preflight refusal had effects: %#v %v calls=%d", receipt, err, calls)
		}
	})
}
