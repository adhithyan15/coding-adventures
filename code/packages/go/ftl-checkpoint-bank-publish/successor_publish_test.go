package ftlcheckpointbankpublish

import (
	"bytes"
	"errors"
	"fmt"
	"reflect"
	"testing"

	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlcheckpointbankmount "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-mount"
	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlcheckpointbankreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-reader"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlpageprogram "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func publishSuccessorFixture(t testing.TB, pages media, area ftlcheckpointlayout.Layout, bank ftlcheckpointlayout.Bank, generation uint64, predecessor ftlcheckpointbankpublicationplan.Predecessor, cutIndex int, cut ftlpageprogram.Cut) (Receipt, error) {
	t.Helper()
	index := 0
	return PublishSuccessor(area, bank, generation, emptySnapshot(), 0, predecessor, pages.read,
		func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
			selected := ftlpageprogram.Cut{Kind: ftlpageprogram.Complete}
			if index == cutIndex {
				selected = cut
			}
			index++
			return pages.program(slot, payload, selected)
		})
}

func TestPublishSuccessorBothOrientationsMountsVersionedAuthority(t *testing.T) {
	for _, oldBank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		t.Run(fmt.Sprintf("old-%d", oldBank), func(t *testing.T) {
			area := testArea(t, 8)
			newBank := ftlcheckpointlayout.BankA
			if oldBank == ftlcheckpointlayout.BankA {
				newBank = ftlcheckpointlayout.BankB
			}
			pages := make(media)
			oldReceipt, err := Publish(area, oldBank, 1, emptySnapshot(), 0, pages.read,
				func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
					return pages.program(slot, payload, ftlpageprogram.Cut{Kind: ftlpageprogram.Complete})
				})
			if err != nil || oldReceipt != (Receipt{Attempted: 2, Acknowledged: 2}) {
				t.Fatalf("seed predecessor receipt=%#v err=%v", oldReceipt, err)
			}
			plan, err := ftlcheckpointbankpublicationplan.ComposeSuccessor(area, newBank, 2, emptySnapshot(), 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1, LeadErases: 0})
			if err != nil {
				t.Fatal(err)
			}
			wantReads := allBankSlots(t, area, newBank, 52)
			var reads []ftlcheckpointlayout.Slot
			var writes []ftlcheckpointlayout.Slot
			receipt, err := PublishSuccessor(area, newBank, 2, emptySnapshot(), 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1, LeadErases: 0},
				func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
					reads = append(reads, slot)
					return pages.read(slot)
				},
				func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
					writes = append(writes, slot)
					return pages.program(slot, payload, ftlpageprogram.Cut{Kind: ftlpageprogram.Complete})
				},
			)
			if err != nil || receipt != (Receipt{Attempted: len(plan.Writes), Acknowledged: len(plan.Writes)}) {
				t.Fatalf("successor receipt=%#v err=%v", receipt, err)
			}
			if !reflect.DeepEqual(reads, wantReads) {
				t.Fatalf("preflight reads=%v want=%v", reads, wantReads)
			}
			var wantWrites []ftlcheckpointlayout.Slot
			for _, write := range plan.Writes {
				wantWrites = append(wantWrites, write.Slot)
			}
			if !reflect.DeepEqual(writes, wantWrites) {
				t.Fatalf("program writes=%v want=%v", writes, wantWrites)
			}
			mounted, err := ftlcheckpointbankmount.MountVersioned(area, pages.read, nil)
			if err != nil || mounted.Authority.Bank != uint8(newBank) || mounted.Authority.Generation != 2 || mounted.PredecessorGeneration != 1 || mounted.PredecessorLeadErases != 0 {
				t.Fatalf("mounted successor=%#v err=%v", mounted, err)
			}
		})
	}
}

func TestPublishSuccessorEveryProgramCutKeepsPredecessorBank(t *testing.T) {
	area := testArea(t, 8)
	cuts := []ftlpageprogram.Cut{{Kind: ftlpageprogram.BeforeAccept}, {Kind: ftlpageprogram.AfterMedia}, {Kind: ftlpageprogram.Complete}}
	for prefix := 0; prefix < 53; prefix++ {
		cuts = append(cuts, ftlpageprogram.Cut{Kind: ftlpageprogram.AfterPrefix, PrefixBytes: prefix})
	}
	for _, oldBank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		newBank := ftlcheckpointlayout.BankA
		if oldBank == ftlcheckpointlayout.BankA {
			newBank = ftlcheckpointlayout.BankB
		}
		seed := make(media)
		_, err := Publish(area, oldBank, 1, emptySnapshot(), 0, seed.read,
			func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
				return seed.program(slot, payload, ftlpageprogram.Cut{Kind: ftlpageprogram.Complete})
			})
		if err != nil {
			t.Fatal(err)
		}
		plan, err := ftlcheckpointbankpublicationplan.ComposeSuccessor(area, newBank, 2, emptySnapshot(), 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1})
		if err != nil {
			t.Fatal(err)
		}
		for writeIndex := range plan.Writes {
			for _, cut := range cuts {
				name := fmt.Sprintf("old-%d-write-%d-kind-%d-prefix-%d", oldBank, writeIndex, cut.Kind, cut.PrefixBytes)
				t.Run(name, func(t *testing.T) {
					pages := make(media)
					for slot, state := range seed {
						state.Bytes = append([]byte(nil), state.Bytes...)
						pages[slot] = state
					}
					receipt, publishErr := publishSuccessorFixture(t, pages, area, newBank, 2, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1}, writeIndex, cut)
					if cut.Kind == ftlpageprogram.Complete {
						if publishErr != nil || receipt != (Receipt{Attempted: len(plan.Writes), Acknowledged: len(plan.Writes)}) {
							t.Fatalf("complete receipt=%#v err=%v", receipt, publishErr)
						}
					} else if publishErr != ErrProgramUnacknowledged || receipt.Attempted != writeIndex+1 || receipt.Acknowledged != writeIndex {
						t.Fatalf("cut receipt=%#v err=%v", receipt, publishErr)
					}
					mounted, mountErr := ftlcheckpointbankmount.MountVersioned(area, pages.read, nil)
					wantGeneration := uint64(1)
					if cut.Kind == ftlpageprogram.Complete || (writeIndex == len(plan.Writes)-1 && cut.Kind == ftlpageprogram.AfterMedia) {
						wantGeneration = 2
					}
					if mountErr != nil || mounted.Authority.Generation != wantGeneration {
						t.Fatalf("selected generation=%d want=%d mount err=%v", mounted.Authority.Generation, wantGeneration, mountErr)
					}
					old, found, readErr := ftlcheckpointbankreader.ReadVersioned(area, oldBank, pages.read)
					if readErr != nil || !found || old.Authority.Generation != 1 {
						t.Fatalf("predecessor bank bytes lost: found=%v authority=%#v err=%v", found, old.Authority, readErr)
					}
				})
			}
		}
	}
}

func TestPublishSuccessorPreflightFirstRefusalAtEveryBankSlot(t *testing.T) {
	area := testArea(t, 8)
	all := allBankSlots(t, area, ftlcheckpointlayout.BankA, 52)
	for index, failedSlot := range all {
		t.Run(fmt.Sprintf("read-error-%d", index), func(t *testing.T) {
			var trace []ftlcheckpointlayout.Slot
			programs := 0
			receipt, err := PublishSuccessor(area, ftlcheckpointlayout.BankA, 2, emptySnapshot(), 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1},
				func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
					trace = append(trace, slot)
					if slot == failedSlot {
						return ftlpageprogram.PageState{}, errInjected
					}
					return erasedPage(), nil
				},
				func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { programs++; return true, nil },
			)
			if receipt != (Receipt{}) || err != errInjected || programs != 0 || !reflect.DeepEqual(trace, all[:index+1]) {
				t.Fatalf("receipt=%#v err=%v programs=%d trace=%v", receipt, err, programs, trace)
			}
		})
		t.Run(fmt.Sprintf("dirty-page-%d", index), func(t *testing.T) {
			var trace []ftlcheckpointlayout.Slot
			programs := 0
			occupied := ftlpageprogram.PageState{Bytes: bytes.Repeat([]byte{0xff}, 53), Programmed: true}
			receipt, err := PublishSuccessor(area, ftlcheckpointlayout.BankA, 2, emptySnapshot(), 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1},
				func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
					trace = append(trace, slot)
					if slot == failedSlot {
						return occupied, nil
					}
					return erasedPage(), nil
				},
				func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { programs++; return true, nil },
			)
			if receipt != (Receipt{}) || err != ErrBankNotErased || programs != 0 || !reflect.DeepEqual(trace, all[:index+1]) {
				t.Fatalf("receipt=%#v err=%v programs=%d trace=%v", receipt, err, programs, trace)
			}
		})
	}
}

func TestPublishSuccessorPlanAndCallbackPrecedence(t *testing.T) {
	area := testArea(t, 8)
	bad := ftlcheckpointrecord.Record{LogicalPages: 0, PhysicalPages: 4}
	if got, err := PublishSuccessor(area, ftlcheckpointlayout.BankA, 2, bad, -1, ftlcheckpointbankpublicationplan.Predecessor{}, nil, nil); !reflect.DeepEqual(got, Receipt{}) || err == nil {
		t.Fatalf("snapshot refusal=%#v err=%v", got, err)
	}
	if got, err := PublishSuccessor(area, ftlcheckpointlayout.Bank(7), 2, emptySnapshot(), -1, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1}, nil, nil); !reflect.DeepEqual(got, Receipt{}) || err != ftlcheckpointlayout.ErrInvalidBank {
		t.Fatalf("bank refusal=%#v err=%v", got, err)
	}
	for _, tc := range []struct {
		name        string
		predecessor ftlcheckpointbankpublicationplan.Predecessor
		want        error
	}{
		{"missing generation", ftlcheckpointbankpublicationplan.Predecessor{}, ftlcheckpointbankauthority.ErrPredecessorGeneration},
		{"nonadjacent generation", ftlcheckpointbankpublicationplan.Predecessor{Generation: 2}, ftlcheckpointbankauthority.ErrGenerationAdjacency},
		{"erase count out of range", ftlcheckpointbankpublicationplan.Predecessor{Generation: 1, LeadErases: uint64(1) << 53}, ftlcheckpointbankauthority.ErrPredecessorEraseCount},
	} {
		t.Run(tc.name, func(t *testing.T) {
			got, err := PublishSuccessor(area, ftlcheckpointlayout.BankA, 2, emptySnapshot(), 0, tc.predecessor, nil, nil)
			if !reflect.DeepEqual(got, Receipt{}) || !errors.Is(err, tc.want) {
				t.Fatalf("predecessor refusal=%#v err=%v want=%v", got, err, tc.want)
			}
		})
	}
	if got, err := PublishSuccessor(area, ftlcheckpointlayout.BankA, 2, emptySnapshot(), 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1}, nil, nil); !reflect.DeepEqual(got, Receipt{}) || err != ErrNilReader {
		t.Fatalf("nil reader=%#v err=%v", got, err)
	}
	if got, err := PublishSuccessor(area, ftlcheckpointlayout.BankA, 2, emptySnapshot(), 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1}, func(ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) { return erasedPage(), nil }, nil); !reflect.DeepEqual(got, Receipt{}) || err != ErrNilProgram {
		t.Fatalf("nil programmer=%#v err=%v", got, err)
	}
}

func TestPublishSuccessorProgramCallbackErrorsPreserveReceipt(t *testing.T) {
	area := testArea(t, 8)
	for _, tc := range []struct {
		name    string
		fail    int
		want    Receipt
		wantErr error
	}{
		{"fragment", 0, Receipt{Attempted: 1}, errInjected},
		{"authority", 1, Receipt{Attempted: 2, Acknowledged: 1}, errInjected},
	} {
		t.Run(tc.name, func(t *testing.T) {
			calls := 0
			receipt, err := PublishSuccessor(area, ftlcheckpointlayout.BankA, 2, emptySnapshot(), 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1},
				func(ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) { return erasedPage(), nil },
				func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) {
					current := calls
					calls++
					if current == tc.fail {
						return false, tc.wantErr
					}
					return true, nil
				},
			)
			if receipt != tc.want || err != tc.wantErr || calls != tc.fail+1 {
				t.Fatalf("receipt=%#v err=%v calls=%d", receipt, err, calls)
			}
		})
	}
}

func TestCleanSuccessorScansUnusedSuffixControl(t *testing.T) {
	area := testArea(t, 8)
	all := allBankSlots(t, area, ftlcheckpointlayout.BankA, 52)
	var trace []ftlcheckpointlayout.Slot
	programs := 0
	occupied := ftlpageprogram.PageState{Bytes: bytes.Repeat([]byte{0xff}, 53), Programmed: true}
	receipt, err := PublishSuccessor(area, ftlcheckpointlayout.BankA, 2, emptySnapshot(), 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1},
		func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
			trace = append(trace, slot)
			if slot == all[len(all)-1] {
				return occupied, nil
			}
			return erasedPage(), nil
		},
		func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { programs++; return true, nil },
	)
	if receipt != (Receipt{}) || err != ErrBankNotErased || programs != 0 || !reflect.DeepEqual(trace, all) {
		t.Fatalf("dirty unused suffix accepted: receipt=%#v err=%v programs=%d reads=%v", receipt, err, programs, trace)
	}
}

func TestCleanSuccessorAuthorityLastControl(t *testing.T) {
	area := testArea(t, 8)
	plan, err := ftlcheckpointbankpublicationplan.ComposeSuccessor(area, ftlcheckpointlayout.BankA, 2, emptySnapshot(), 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1})
	if err != nil {
		t.Fatal(err)
	}
	var writes []ftlcheckpointlayout.Slot
	receipt, err := PublishSuccessor(area, ftlcheckpointlayout.BankA, 2, emptySnapshot(), 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1},
		func(ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) { return erasedPage(), nil },
		func(slot ftlcheckpointlayout.Slot, _ [53]byte) (bool, error) {
			writes = append(writes, slot)
			return true, nil
		},
	)
	if err != nil || receipt != (Receipt{Attempted: len(plan.Writes), Acknowledged: len(plan.Writes)}) || len(writes) != len(plan.Writes) || writes[len(writes)-1] != plan.Writes[len(plan.Writes)-1].Slot {
		t.Fatalf("successor authority was not programmed after fragments: writes=%v receipt=%#v err=%v", writes, receipt, err)
	}
}

func FuzzPublishSuccessorPreflight(f *testing.F) {
	f.Add(byte(0), byte(0), byte(0), byte(0), false)
	f.Add(byte(1), byte(7), byte(1), byte(52), true)
	f.Add(byte(0), byte(3), byte(2), byte(10), false)
	f.Add(byte(1), byte(6), byte(3), byte(52), false)
	f.Fuzz(func(t *testing.T, bankByte, pageByte, cutKind, prefix byte, occupied bool) {
		area := testArea(t, 8)
		bank := ftlcheckpointlayout.Bank(bankByte % 2)
		pages := make(media)
		if occupied {
			pages[ftlcheckpointlayout.Slot{Block: int64(bank), Page: int64(pageByte % 8)}] = ftlpageprogram.PageState{Bytes: bytes.Repeat([]byte{0xff}, 53), Programmed: true}
		}
		programs, index := 0, 0
		cutAt := int(pageByte % 2)
		cut := ftlpageprogram.Cut{Kind: ftlpageprogram.Complete}
		switch cutKind % 4 {
		case 0:
			cut = ftlpageprogram.Cut{Kind: ftlpageprogram.BeforeAccept}
		case 1:
			cut = ftlpageprogram.Cut{Kind: ftlpageprogram.AfterPrefix, PrefixBytes: int(prefix % 53)}
		case 2:
			cut = ftlpageprogram.Cut{Kind: ftlpageprogram.AfterMedia}
		}
		receipt, err := PublishSuccessor(area, bank, 2, emptySnapshot(), 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1}, pages.read,
			func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
				selected := ftlpageprogram.Cut{Kind: ftlpageprogram.Complete}
				if index == cutAt {
					selected = cut
				}
				index++
				programs++
				return pages.program(slot, payload, selected)
			})
		if occupied {
			if err != ErrBankNotErased || receipt != (Receipt{}) || programs != 0 {
				t.Fatalf("preflight refusal had effects: %#v err=%v programs=%d", receipt, err, programs)
			}
		} else if cutKind%4 == 3 {
			if err != nil || receipt != (Receipt{Attempted: 2, Acknowledged: 2}) || programs != 2 {
				t.Fatalf("complete publish: %#v err=%v programs=%d", receipt, err, programs)
			}
		} else if err != ErrProgramUnacknowledged || receipt != (Receipt{Attempted: cutAt + 1, Acknowledged: cutAt}) || programs != cutAt+1 {
			t.Fatalf("cut receipt: %#v err=%v programs=%d", receipt, err, programs)
		}
	})
}
