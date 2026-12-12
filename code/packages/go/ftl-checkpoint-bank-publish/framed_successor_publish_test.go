package ftlcheckpointbankpublish

import (
	"bytes"
	"encoding/binary"
	"encoding/hex"
	"fmt"
	"reflect"
	"testing"

	ftlcheckpointauthoritypage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-authority-page"
	ftlcheckpointbankauthority "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-authority"
	ftlcheckpointbankpublicationplan "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-checkpoint-bank-publication-plan"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlcheckpointfragments "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-fragments"
	ftlcheckpointlayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-layout"
	ftlcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-checkpoint-record"
	ftlpageprogram "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

// These vectors are independently fixed canonical FTLC v2 frames from the
// codec qualification set. Their final mixed sequences are 2, 0x0102030405060708,
// and MaxUint64 respectively.
var framedV2Hex = []string{
	"46544c43020101020000000046544c520100000101000000000000000200000000000000000000000000000001000000000000000000000000000000a8b77515f142c2f9",
	"46544c43020103060200000046544c5201002a0908070605040302018070605040302010ab89674523010000120100000000000000000000000000006cc8ca9600047b0000000000000000000000000000000201c801000000000000ab89674523010000558b127b",
	"46544c43020140804000000046544c5201017f80ffffffffffffffffffffffffffffffffffffffffffff1f008101000000000080010000000000008035e4ff45007f00000000000000800000000000000000017e0100000000000080f103000000000000027d0200000000000080e207000000000000037c0300000000000080d30b000000000000047b0400000000000080c40f000000000000057a0500000000000080b51300000000000006790600000000000080a61700000000000007780700000000000080971b00000000000008770800000000000080881f0000000000000976090000000000008079230000000000000a750a000000000000806a270000000000000b740b000000000000805b2b0000000000000c730c000000000000804c2f0000000000000d720d000000000000803d330000000000000e710e000000000000802e370000000000000f700f000000000000801f3b000000000000106f1000000000000080103f000000000000116e11000000000000800143000000000000126d1200000000000080f246000000000000136c1300000000000080e34a000000000000146b1400000000000080d44e000000000000156a1500000000000080c55200000000000016691600000000000080b65600000000000017681700000000000080a75a00000000000018671800000000000080985e0000000000001966190000000000008089620000000000001a651a000000000000807a660000000000001b641b000000000000806b6a0000000000001c631c000000000000805c6e0000000000001d621d000000000000804d720000000000001e611e000000000000803e760000000000001f601f000000000000802f7a000000000000205f2000000000000080207e000000000000215e21000000000000801182000000000000225d22000000000000800286000000000000235c2300000000000080f389000000000000245b2400000000000080e48d000000000000255a2500000000000080d59100000000000026592600000000000080c69500000000000027582700000000000080b79900000000000028572800000000000080a89d0000000000002956290000000000008099a10000000000002a552a000000000000808aa50000000000002b542b000000000000807ba90000000000002c532c000000000000806cad0000000000002d522d000000000000805db10000000000002e512e000000000000804eb50000000000002f502f000000000000803fb9000000000000304f300000000000008030bd000000000000314e310000000000008021c1000000000000324d320000000000008012c5000000000000334c330000000000008003c9000000000000344b3400000000000080f4cc000000000000354a3500000000000080e5d000000000000036493600000000000080d6d400000000000037483700000000000080c7d800000000000038473800000000000080b8dc00000000000039463900000000000080a9e00000000000003a453a000000000000809ae40000000000003b443b000000000000808be80000000000003c433c000000000000807cec0000000000003d423d000000000000806df00000000000003e413e000000000000805ef40000000000003f403f000000000000804ff80000000000001725e1be",
}

func framedV2Fixtures(t testing.TB) [][]byte {
	t.Helper()
	frames := make([][]byte, len(framedV2Hex))
	for i, value := range framedV2Hex {
		frame, err := hex.DecodeString(value)
		if err != nil {
			t.Fatal(err)
		}
		frames[i] = frame
	}
	return frames
}

var framedV2Sequences = []uint64{2, 0x0102030405060708, ^uint64(0)}

func TestPublishFramedSuccessorMatchesTypedVersionOne(t *testing.T) {
	area := testArea(t, 8)
	predecessor := ftlcheckpointbankpublicationplan.Predecessor{Generation: 1, LeadErases: 3}
	for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
		for _, snapshot := range []ftlcheckpointrecord.Record{emptySnapshot()} {
			frame, err := ftlcheckpointrecord.Encode(snapshot)
			if err != nil {
				t.Fatal(err)
			}
			sequence := uint64(0)
			typedMedia, framedMedia := make(media), make(media)
			var typedReads, framedReads, typedWrites, framedWrites []ftlcheckpointlayout.Slot
			typedReceipt, typedErr := PublishSuccessor(area, bank, 2, snapshot, 0, predecessor,
				func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
					typedReads = append(typedReads, slot)
					return typedMedia.read(slot)
				},
				func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
					typedWrites = append(typedWrites, slot)
					return typedMedia.program(slot, payload, ftlpageprogram.Cut{Kind: ftlpageprogram.Complete})
				})
			framedReceipt, framedErr := PublishFramedSuccessor(area, bank, 2, frame, sequence, 0, predecessor,
				func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
					framedReads = append(framedReads, slot)
					return framedMedia.read(slot)
				},
				func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
					framedWrites = append(framedWrites, slot)
					return framedMedia.program(slot, payload, ftlpageprogram.Cut{Kind: ftlpageprogram.Complete})
				})
			if typedErr != nil || framedErr != nil || typedReceipt != framedReceipt || !reflect.DeepEqual(typedReads, framedReads) || !reflect.DeepEqual(typedWrites, framedWrites) || !reflect.DeepEqual(typedMedia, framedMedia) {
				t.Fatalf("bank %d typed/framed mismatch: receipts=%#v/%#v errors=%v/%v reads=%v/%v writes=%v/%v", bank, typedReceipt, framedReceipt, typedErr, framedErr, typedReads, framedReads, typedWrites, framedWrites)
			}
		}
	}
}

func TestPublishFramedSuccessorV2UsesExactLengthAndAuthority(t *testing.T) {
	frames := framedV2Fixtures(t)
	predecessor := ftlcheckpointbankpublicationplan.Predecessor{Generation: 8, LeadErases: 23}
	for fixtureIndex, frame := range frames {
		for _, bank := range []ftlcheckpointlayout.Bank{ftlcheckpointlayout.BankA, ftlcheckpointlayout.BankB} {
			t.Run(fmt.Sprintf("frame-%d-bank-%d", fixtureIndex, bank), func(t *testing.T) {
				area := testArea(t, 32)
				sequence := framedV2Sequences[fixtureIndex]
				plan, err := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, bank, 9, frame, sequence, 2, predecessor)
				if err != nil {
					t.Fatal(err)
				}
				pages := make(media)
				var reads, writes []ftlcheckpointlayout.Slot
				receipt, err := PublishFramedSuccessor(area, bank, 9, frame, sequence, 2, predecessor,
					func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
						reads = append(reads, slot)
						return pages.read(slot)
					},
					func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
						writes = append(writes, slot)
						return pages.program(slot, payload, ftlpageprogram.Cut{Kind: ftlpageprogram.Complete})
					})
				if err != nil || receipt != (Receipt{Attempted: len(plan.Writes), Acknowledged: len(plan.Writes)}) {
					t.Fatalf("receipt=%#v err=%v", receipt, err)
				}
				if want := allBankSlots(t, area, bank, int64(len(frame))); !reflect.DeepEqual(reads, want) {
					t.Fatalf("preflight=%v want actual-frame scan %v", reads, want)
				}
				var wantWrites []ftlcheckpointlayout.Slot
				for _, write := range plan.Writes {
					wantWrites = append(wantWrites, write.Slot)
				}
				if !reflect.DeepEqual(writes, wantWrites) {
					t.Fatalf("writes=%v want=%v", writes, wantWrites)
				}
				states := make([]ftlpageprogram.PageState, len(plan.Writes)-1)
				for i := range states {
					states[i], _ = pages.read(plan.Writes[i].Slot)
				}
				assembled, err := ftlcheckpointfragments.UnpackFrame(int64(len(frame)), states)
				if err != nil || !bytes.Equal(assembled, frame) {
					t.Fatalf("reassembled frame=%x err=%v", assembled, err)
				}
				authorityPage, _ := pages.read(plan.Writes[len(plan.Writes)-1].Slot)
				binding, state, err := ftlcheckpointauthoritypage.InspectVersioned(authorityPage)
				wantAuthority := ftlcheckpointbankauthority.Record{Bank: uint8(bank), Generation: 9, MixedSequence: sequence, CheckpointLength: uint32(len(frame)), CheckpointChecksum: binary.LittleEndian.Uint32(frame[len(frame)-4:])}
				if err != nil || state != ftlmappingrecordpage.Committed || binding.Authority != wantAuthority || binding.PredecessorGeneration != predecessor.Generation || binding.PredecessorLeadErases != predecessor.LeadErases {
					t.Fatalf("authority=%#v state=%v err=%v want=%#v", binding, state, err, wantAuthority)
				}
			})
		}
	}
}

func TestPublishFramedSuccessorActualAuthorityCuts(t *testing.T) {
	frame := framedV2Fixtures(t)[1]
	area := testArea(t, 12)
	bank := ftlcheckpointlayout.BankB
	predecessor := ftlcheckpointbankpublicationplan.Predecessor{Generation: 8, LeadErases: 23}
	plan, err := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, bank, 9, frame, framedV2Sequences[1], 0, predecessor)
	if err != nil {
		t.Fatal(err)
	}
	for writeIndex := range plan.Writes {
		for prefix := 0; prefix < ftlcheckpointauthoritypage.SlotSize; prefix++ {
			t.Run(fmt.Sprintf("write-%d-prefix-%d", writeIndex, prefix), func(t *testing.T) {
				pages := make(media)
				calls := 0
				receipt, publishErr := PublishFramedSuccessor(area, bank, 9, frame, framedV2Sequences[1], 0, predecessor, pages.read,
					func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
						cut := ftlpageprogram.Cut{Kind: ftlpageprogram.Complete}
						if calls == writeIndex {
							cut = ftlpageprogram.Cut{Kind: ftlpageprogram.AfterPrefix, PrefixBytes: prefix}
						}
						calls++
						return pages.program(slot, payload, cut)
					})
				if publishErr != ErrProgramUnacknowledged || receipt.Attempted != writeIndex+1 || receipt.Acknowledged != writeIndex {
					t.Fatalf("cut receipt=%#v err=%v", receipt, publishErr)
				}
				authorityPage, _ := pages.read(plan.Writes[len(plan.Writes)-1].Slot)
				binding, state, inspectErr := ftlcheckpointauthoritypage.InspectVersioned(authorityPage)
				wantState := ftlmappingrecordpage.Erased
				if writeIndex == len(plan.Writes)-1 {
					wantState = ftlmappingrecordpage.Spent
				}
				if inspectErr != nil || state != wantState {
					t.Fatalf("authority visible before final full program: %#v %v %v", binding, state, inspectErr)
				}
			})
		}
	}
	t.Run("authority-after-media-is-durable-with-lost-ack", func(t *testing.T) {
		pages := make(media)
		calls := 0
		receipt, publishErr := PublishFramedSuccessor(area, bank, 9, frame, framedV2Sequences[1], 0, predecessor, pages.read,
			func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
				cut := ftlpageprogram.Cut{Kind: ftlpageprogram.Complete}
				if calls == len(plan.Writes)-1 {
					cut = ftlpageprogram.Cut{Kind: ftlpageprogram.AfterMedia}
				}
				calls++
				return pages.program(slot, payload, cut)
			})
		if publishErr != ErrProgramUnacknowledged || receipt != (Receipt{Attempted: len(plan.Writes), Acknowledged: len(plan.Writes) - 1}) {
			t.Fatalf("lost final ack receipt=%#v err=%v", receipt, publishErr)
		}
		page, _ := pages.read(plan.Writes[len(plan.Writes)-1].Slot)
		binding, state, inspectErr := ftlcheckpointauthoritypage.InspectVersioned(page)
		if inspectErr != nil || state != ftlmappingrecordpage.Committed || binding.Authority.Generation != 9 {
			t.Fatalf("authority not durable after media: %#v %v %v", binding, state, inspectErr)
		}
	})
}

func TestPublishFramedSuccessorPreflightEveryCoordinate(t *testing.T) {
	frame := framedV2Fixtures(t)[1]
	area := testArea(t, 8)
	bank := ftlcheckpointlayout.BankA
	all := allBankSlots(t, area, bank, int64(len(frame)))
	for index, failedSlot := range all {
		t.Run(fmt.Sprintf("read-error-%d", index), func(t *testing.T) {
			var trace []ftlcheckpointlayout.Slot
			programs := 0
			receipt, err := PublishFramedSuccessor(area, bank, 9, frame, framedV2Sequences[1], 2, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8},
				func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
					trace = append(trace, slot)
					if slot == failedSlot {
						return ftlpageprogram.PageState{}, errInjected
					}
					return erasedPage(), nil
				},
				func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { programs++; return true, nil })
			if receipt != (Receipt{}) || err != errInjected || programs != 0 || !reflect.DeepEqual(trace, all[:index+1]) {
				t.Fatalf("read fault receipt=%#v err=%v programs=%d trace=%v", receipt, err, programs, trace)
			}
		})
		t.Run(fmt.Sprintf("occupied-%d", index), func(t *testing.T) {
			var trace []ftlcheckpointlayout.Slot
			programs := 0
			occupied := ftlpageprogram.PageState{Bytes: bytes.Repeat([]byte{0xff}, 53), Programmed: true}
			receipt, err := PublishFramedSuccessor(area, bank, 9, frame, framedV2Sequences[1], 2, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8},
				func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
					trace = append(trace, slot)
					if slot == failedSlot {
						return occupied, nil
					}
					return erasedPage(), nil
				},
				func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { programs++; return true, nil })
			if receipt != (Receipt{}) || err != ErrBankNotErased || programs != 0 || !reflect.DeepEqual(trace, all[:index+1]) {
				t.Fatalf("occupied refusal receipt=%#v err=%v programs=%d trace=%v", receipt, err, programs, trace)
			}
		})
	}
}

func TestPublishFramedSuccessorPrecedenceAndReceipts(t *testing.T) {
	area := testArea(t, 8)
	frame := framedV2Fixtures(t)[0]
	predecessor := ftlcheckpointbankpublicationplan.Predecessor{Generation: 1}
	badWidth := []byte{1, 2, 3}
	if receipt, err := PublishFramedSuccessor(area, ftlcheckpointlayout.BankA, 2, badWidth, 2, 0, predecessor, nil, nil); receipt != (Receipt{}) || err != ftlcheckpointlayout.ErrFrameSize {
		t.Fatalf("frame reservation precedes callbacks: %#v %v", receipt, err)
	}
	if receipt, err := PublishFramedSuccessor(area, ftlcheckpointlayout.Bank(7), 2, frame, 2, 0, predecessor, nil, nil); receipt != (Receipt{}) || err != ftlcheckpointlayout.ErrInvalidBank {
		t.Fatalf("plan refusal precedes callbacks: %#v %v", receipt, err)
	}
	if receipt, err := PublishFramedSuccessor(area, ftlcheckpointlayout.BankA, 2, frame, 2, 0, predecessor, nil, nil); receipt != (Receipt{}) || err != ErrNilReader {
		t.Fatalf("nil reader: %#v %v", receipt, err)
	}
	read := func(ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) { return erasedPage(), nil }
	if receipt, err := PublishFramedSuccessor(area, ftlcheckpointlayout.BankA, 2, frame, 2, 0, predecessor, read, nil); receipt != (Receipt{}) || err != ErrNilProgram {
		t.Fatalf("nil program: %#v %v", receipt, err)
	}
	for _, tc := range []struct {
		name        string
		generation  uint64
		predecessor ftlcheckpointbankpublicationplan.Predecessor
	}{
		{name: "missing predecessor", generation: 2},
		{name: "nonadjacent predecessor", generation: 3, predecessor: ftlcheckpointbankpublicationplan.Predecessor{Generation: 1}},
		{name: "zero successor generation", generation: 0, predecessor: ftlcheckpointbankpublicationplan.Predecessor{Generation: 1}},
	} {
		t.Run(tc.name, func(t *testing.T) {
			_, expectedErr := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, ftlcheckpointlayout.BankA, tc.generation, frame, 2, 0, tc.predecessor)
			if expectedErr == nil {
				t.Fatal("invalid planning case unexpectedly composed")
			}
			receipt, actualErr := PublishFramedSuccessor(area, ftlcheckpointlayout.BankA, tc.generation, frame, 2, 0, tc.predecessor, nil, nil)
			if receipt != (Receipt{}) || actualErr != expectedErr {
				t.Fatalf("planning refusal=%#v %v want zero/%v", receipt, actualErr, expectedErr)
			}
		})
	}
	calls := 0
	plan, err := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, ftlcheckpointlayout.BankA, 2, frame, 2, 0, predecessor)
	if err != nil {
		t.Fatal(err)
	}
	for failedAt := range plan.Writes {
		calls = 0
		receipt, publishErr := PublishFramedSuccessor(area, ftlcheckpointlayout.BankA, 2, frame, 2, 0, predecessor, read,
			func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) {
				current := calls
				calls++
				if current == failedAt {
					return false, errInjected
				}
				return true, nil
			})
		want := Receipt{Attempted: failedAt + 1, Acknowledged: failedAt}
		if receipt != want || publishErr != errInjected || calls != failedAt+1 {
			t.Fatalf("callback refusal at %d receipt=%#v err=%v calls=%d want=%#v", failedAt, receipt, publishErr, calls, want)
		}
	}
}

func TestCleanFramedSuccessorScansUnusedSuffixControl(t *testing.T) {
	area := testArea(t, 8)
	frame := framedV2Fixtures(t)[0]
	all := allBankSlots(t, area, ftlcheckpointlayout.BankA, int64(len(frame)))
	var trace []ftlcheckpointlayout.Slot
	programs := 0
	occupied := ftlpageprogram.PageState{Bytes: bytes.Repeat([]byte{0xff}, 53), Programmed: true}
	receipt, err := PublishFramedSuccessor(area, ftlcheckpointlayout.BankA, 2, frame, 2, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1},
		func(slot ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) {
			trace = append(trace, slot)
			if slot == all[len(all)-1] {
				return occupied, nil
			}
			return erasedPage(), nil
		},
		func(ftlcheckpointlayout.Slot, [53]byte) (bool, error) { programs++; return true, nil })
	if receipt != (Receipt{}) || err != ErrBankNotErased || programs != 0 || !reflect.DeepEqual(trace, all) {
		t.Fatalf("framed dirty suffix: receipt=%#v err=%v programs=%d reads=%v", receipt, err, programs, trace)
	}
}

func TestCleanFramedSuccessorAuthorityLastControl(t *testing.T) {
	area := testArea(t, 8)
	frame := framedV2Fixtures(t)[0]
	plan, err := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, ftlcheckpointlayout.BankA, 2, frame, 2, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1})
	if err != nil {
		t.Fatal(err)
	}
	var writes []ftlcheckpointlayout.Slot
	receipt, err := PublishFramedSuccessor(area, ftlcheckpointlayout.BankA, 2, frame, 2, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 1},
		func(ftlcheckpointlayout.Slot) (ftlpageprogram.PageState, error) { return erasedPage(), nil },
		func(slot ftlcheckpointlayout.Slot, _ [53]byte) (bool, error) {
			writes = append(writes, slot)
			return true, nil
		})
	if err != nil || receipt != (Receipt{Attempted: len(plan.Writes), Acknowledged: len(plan.Writes)}) || len(writes) != len(plan.Writes) || writes[len(writes)-1] != plan.Writes[len(plan.Writes)-1].Slot {
		t.Fatalf("framed authority order=%v receipt=%#v err=%v", writes, receipt, err)
	}
}

func FuzzPublishFramedSuccessorPreflight(f *testing.F) {
	for i := range framedV2Hex {
		f.Add(byte(i), byte(i*19), byte(i*7), false)
	}
	f.Fuzz(func(t *testing.T, bankByte, cutByte, pageByte byte, occupied bool) {
		frames := framedV2Fixtures(t)
		index := int(pageByte) % len(frames)
		frame := frames[index]
		sequence := framedV2Sequences[index]
		bank := ftlcheckpointlayout.Bank(bankByte % 2)
		area := testArea(t, 32)
		plan, planErr := ftlcheckpointbankpublicationplan.ComposeFramedSuccessor(area, bank, 9, frame, sequence, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8})
		if planErr != nil {
			t.Fatal(planErr)
		}
		pages := make(media)
		if occupied {
			pages[ftlcheckpointlayout.Slot{Block: int64(bank), Page: int64(pageByte % 8)}] = ftlpageprogram.PageState{Bytes: bytes.Repeat([]byte{0xff}, 53), Programmed: true}
		}
		calls := 0
		cut := ftlpageprogram.Cut{Kind: ftlpageprogram.Complete}
		switch cutByte % 4 {
		case 0:
			cut = ftlpageprogram.Cut{Kind: ftlpageprogram.BeforeAccept}
		case 1:
			cut = ftlpageprogram.Cut{Kind: ftlpageprogram.AfterPrefix, PrefixBytes: int(cutByte % 53)}
		case 2:
			cut = ftlpageprogram.Cut{Kind: ftlpageprogram.AfterMedia}
		}
		receipt, err := PublishFramedSuccessor(area, bank, 9, frame, sequence, 0, ftlcheckpointbankpublicationplan.Predecessor{Generation: 8}, pages.read,
			func(slot ftlcheckpointlayout.Slot, payload [53]byte) (bool, error) {
				selected := ftlpageprogram.Cut{Kind: ftlpageprogram.Complete}
				if calls == 0 {
					selected = cut
				}
				calls++
				return pages.program(slot, payload, selected)
			})
		if occupied {
			if receipt != (Receipt{}) || err != ErrBankNotErased {
				t.Fatalf("occupied preflight had effects: %#v %v", receipt, err)
			}
			return
		}
		if cutByte%4 == 3 {
			if err != nil || receipt != (Receipt{Attempted: len(plan.Writes), Acknowledged: len(plan.Writes)}) {
				t.Fatalf("complete publish result=%#v %v", receipt, err)
			}
			return
		}
		if err != ErrProgramUnacknowledged || receipt != (Receipt{Attempted: 1}) {
			t.Fatalf("cut result=%#v %v", receipt, err)
		}
	})
}
