package ftlmetadatadevice

import (
	"errors"
	"fmt"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmetadatarecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestDurableWriteEveryMappingCutReopensExactPublication(t *testing.T) {
	dataCut := ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
	mapCuts := []ftlnandrelocation.Cut{{Kind: nandpageprogramcuts.BeforeAccept}}
	for prefix := 0; prefix < metadataRecordPageSize; prefix++ {
		mapCuts = append(mapCuts, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
	}
	mapCuts = append(mapCuts, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia}, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	for _, mapCut := range mapCuts {
		t.Run(mapCutName(mapCut), func(t *testing.T) {
			recovered, layout, ledger, profile := reopenDurableWriteSeed(t)
			payload := recoveryPage(0x72)
			before := durableMedia(t, recovered)
			next, receipt, err := recovered.Write(0, payload, DurableWriteCut{Data: dataCut, Mapping: mapCut})
			if err != nil {
				t.Fatalf("durable write: %v", err)
			}
			if receipt.DataPhysical != 7 || !receipt.DataProgrammed || receipt.Metadata != (MetadataSlotAddress{Block: 2, Page: 1}) || receipt.Sequence != 4 {
				t.Fatalf("receipt=%+v", receipt)
			}
			wantDurable := mapCut.Kind == nandpageprogramcuts.AfterMedia || mapCut.Kind == nandpageprogramcuts.Complete
			wantAck := mapCut.Kind == nandpageprogramcuts.Complete
			if receipt.Durable != wantDurable || receipt.Acknowledged != wantAck {
				t.Fatalf("durability receipt=%+v", receipt)
			}
			observation, err := ObserveMetadataRecord(next.device, layout, ledger, profile, receipt.Metadata.Block, receipt.Metadata.Page)
			if err != nil {
				t.Fatal(err)
			}
			if wantDurable {
				if observation.Slot.State != ftlmetadatarecordpage.Committed || observation.Slot.Mapping != (ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 4, Logical: 0, Physical: 7, CompletedErases: 0, PriorPublication: 3}) {
					t.Fatalf("committed record=%+v", observation)
				}
				got, present, readErr := next.Read(0)
				if readErr != nil || !present || !reflect.DeepEqual(got, payload) {
					t.Fatalf("published read=%x/%t/%v", got, present, readErr)
				}
			} else {
				if observation.Slot.State == ftlmetadatarecordpage.Committed {
					t.Fatalf("uncommitted cut exposed record: %+v", observation)
				}
				got, present, readErr := next.Read(0)
				if readErr != nil || !present || !reflect.DeepEqual(got, recoveryPage(0x12)) {
					t.Fatalf("old owner after spent slot=%x/%t/%v", got, present, readErr)
				}
			}
			if !reflect.DeepEqual(before, durableMedia(t, recovered)) {
				t.Fatal("write changed predecessor media")
			}
			payload[0] ^= 0xff
			read, present, readErr := next.Read(0)
			wantRead := recoveryPage(0x12)
			if wantDurable {
				wantRead = recoveryPage(0x72)
			}
			if readErr != nil || !present || !reflect.DeepEqual(read, wantRead) {
				t.Fatal("input payload aliases returned device")
			}
		})
	}
}

func TestDurableWriteDataCutsReopenAndKeepOldOwner(t *testing.T) {
	for _, dataCut := range []ftlnandrelocation.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: metadataRecordPageSize - 1},
		{Kind: nandpageprogramcuts.AfterMedia},
	} {
		t.Run(mapCutName(dataCut), func(t *testing.T) {
			recovered, _, _, _ := reopenDurableWriteSeed(t)
			payload := recoveryPage(0x77)
			next, receipt, err := recovered.Write(0, payload, DurableWriteCut{Data: dataCut})
			if err != nil {
				t.Fatalf("unacknowledged data write: %v", err)
			}
			if receipt.DataPhysical != 7 || receipt.Metadata != (MetadataSlotAddress{}) || receipt.Sequence != 0 || receipt.Durable || receipt.Acknowledged {
				t.Fatalf("unacknowledged data receipt=%+v", receipt)
			}
			wantProgrammed := dataCut.Kind != nandpageprogramcuts.BeforeAccept
			if receipt.DataProgrammed != wantProgrammed {
				t.Fatalf("data consumption receipt=%+v", receipt)
			}
			got, present, readErr := next.Read(0)
			if readErr != nil || !present || !reflect.DeepEqual(got, recoveryPage(0x12)) {
				t.Fatalf("unacknowledged data changed old owner: %x/%t/%v", got, present, readErr)
			}
		})
	}
}

func TestDurableWriteRefusalsPreserveValueAndCutPairPrecedesAdmission(t *testing.T) {
	recovered, _, ledger, profile := reopenDurableWriteSeed(t)
	input := DurableWriteCut{Data: ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterPrefix}, Mapping: ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}}
	if got, receipt, err := recovered.Write(-1, recoveryPage(1), input); !errors.Is(err, ErrUnreachableMappingCut) || !reflect.DeepEqual(got, recovered) || !reflect.DeepEqual(receipt, DurableWriteReceipt{}) {
		t.Fatalf("unreachable map cut must precede address/admission: %+v/%+v/%v", got, receipt, err)
	}
	if got, receipt, err := recovered.Write(-1, recoveryPage(1), DurableWriteCut{Data: ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}}); !errors.Is(err, ftlpagemap.ErrInvalidLogicalPage) || !reflect.DeepEqual(got, recovered) || !reflect.DeepEqual(receipt, DurableWriteReceipt{}) {
		t.Fatalf("protected data refusal: %+v/%+v/%v", got, receipt, err)
	}
	if got, receipt, err := recovered.Write(0, recoveryPage(1), DurableWriteCut{Data: ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}, Mapping: ftlnandrelocation.Cut{Kind: 255}}); !errors.Is(err, nandpageprogramcuts.ErrInvalidCut) || !reflect.DeepEqual(got, recovered) || !reflect.DeepEqual(receipt, DurableWriteReceipt{}) {
		t.Fatalf("mapping refusal leaked data result: %+v/%+v/%v", got, receipt, err)
	}

	fullMedia, fullLayout, _ := settledRecoveryHistoryVariant(t, 1, false, true, 0x10)
	full, err := ReopenCaptured(fullMedia, fullLayout, ledger, profile)
	if err != nil {
		t.Fatalf("reopen full metadata history: %v", err)
	}
	if got, receipt, gotErr := full.Write(0, recoveryPage(4), DurableWriteCut{Data: ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}}); !errors.Is(gotErr, ErrMetadataWindowFull) || !reflect.DeepEqual(got, full) || !reflect.DeepEqual(receipt, DurableWriteReceipt{}) {
		t.Fatalf("full window must precede data write: %+v/%+v/%v", got, receipt, gotErr)
	}
}

func TestDurableWriteUsesPriorPublicationFromMixedWindow(t *testing.T) {
	media, layout, profile := settledRecoveryHistory(t)
	_, ledger, _ := newMetadataStack(t, 4, 8, 2, []int64{0, 2})
	recovered, err := ReopenCaptured(media, layout, ledger, profile)
	if err != nil {
		t.Fatal(err)
	}
	next, receipt, err := recovered.Write(0, recoveryPage(0x12), DurableWriteCut{
		Data:    ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete},
		Mapping: ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete},
	})
	if err != nil || receipt.Sequence != 4 || !receipt.Durable || !receipt.Acknowledged {
		t.Fatalf("equal-byte write receipt=%+v err=%v", receipt, err)
	}
	observation, err := ObserveMetadataRecord(next.device, layout, ledger, profile, receipt.Metadata.Block, receipt.Metadata.Page)
	if err != nil || observation.Slot.Mapping.PriorPublication != 3 {
		t.Fatalf("mixed-rank prior publication=%+v err=%v", observation, err)
	}
}

func TestDurableWriteAfterMixedLossUsesNoPriorOwner(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 6, 12, 2, []int64{0, 2, 4})
	device := newMetadataDevice(t, 1, 12, 2)
	for index := 0; index < 4; index++ {
		var err error
		device, _, err = WriteData(device, layout, ledger, 0, recoveryPage(byte(0x20+index)), completeCut())
		if err != nil {
			t.Fatalf("seed data %d: %v", index, err)
		}
	}
	var err error
	device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, 0, 0, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 2}, completeProgramCut())
	if err != nil {
		t.Fatalf("program first mapping: %v", err)
	}
	intent := ftleraseroleevidence.RetainedIntent{Sequence: 2, Block: 1, Stale: []bool{true, true}}
	device, _, err = ProgramEraseIntentSlot(device, layout, ledger, profile, 0, 1, intent, completeProgramCut())
	if err != nil {
		t.Fatalf("program erase intent: %v", err)
	}
	device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, 2, 0, ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 3, Logical: 0, Physical: 7, PriorPublication: 1}, completeProgramCut())
	if err != nil {
		t.Fatalf("program replacement mapping: %v", err)
	}
	device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, 2, 1, ftlmappingrecord.Record{Kind: ftlmappingrecord.Lose, Sequence: 4, Logical: 0, Physical: 7, PriorPublication: 3}, completeProgramCut())
	if err != nil {
		t.Fatalf("program loss: %v", err)
	}
	device, _, err = device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatalf("interrupt retained data block: %v", err)
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	recovered, err := ReopenCaptured(media, layout, ledger, profile)
	if err != nil {
		t.Fatalf("reopen mixed lost-owner history: %v", err)
	}
	if _, present, err := recovered.Read(0); err != nil || present {
		t.Fatalf("durable loss left owner: present=%t err=%v", present, err)
	}
	next, receipt, err := recovered.Write(0, recoveryPage(0x69), DurableWriteCut{
		Data:    ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete},
		Mapping: ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete},
	})
	if err != nil || receipt.Sequence != 5 || receipt.DataPhysical != 10 || !receipt.Durable || !receipt.Acknowledged {
		t.Fatalf("write after loss receipt=%+v err=%v", receipt, err)
	}
	observation, err := ObserveMetadataRecord(next.device, layout, ledger, profile, receipt.Metadata.Block, receipt.Metadata.Page)
	if err != nil || observation.Slot.Mapping.PriorPublication != 0 {
		t.Fatalf("loss must reset prior publication rank: %+v err=%v", observation, err)
	}
	read, present, err := next.Read(0)
	if err != nil || !present || !reflect.DeepEqual(read, recoveryPage(0x69)) {
		t.Fatalf("new post-loss owner=%x/%t/%v", read, present, err)
	}
}

func TestDurableWriteRecordsCurrentTargetEraseGeneration(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 4, 8, 2, []int64{0, 2})
	device := newMetadataDevice(t, 2, 8, 2)
	for index := 0; index < 4; index++ {
		var err error
		device, _, err = WriteData(device, layout, ledger, 0, recoveryPage(byte(0x30+index)), completeCut())
		if err != nil {
			t.Fatalf("seed first logical page %d: %v", index, err)
		}
	}
	device, _, err := device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil {
		t.Fatalf("advance target erase generation: %v", err)
	}
	device, _, err = WriteData(device, layout, ledger, 1, recoveryPage(0x51), completeCut())
	if err != nil {
		t.Fatalf("place second logical page in generation one: %v", err)
	}
	for _, record := range []ftlmappingrecord.Record{
		{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 7},
		{Kind: ftlmappingrecord.Publish, Sequence: 2, Logical: 1, Physical: 2, CompletedErases: 1},
	} {
		page := int64(record.Sequence - 1)
		device, _, err = ProgramMetadataSlot(device, layout, ledger, profile, 0, page, record, completeProgramCut())
		if err != nil {
			t.Fatalf("program generation history record: %v", err)
		}
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	recovered, err := ReopenCaptured(media, layout, ledger, profile)
	if err != nil {
		t.Fatalf("reopen generation-one map: %v", err)
	}
	next, receipt, err := recovered.Write(1, recoveryPage(0x52), DurableWriteCut{
		Data:    ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete},
		Mapping: ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete},
	})
	if err != nil || receipt.DataPhysical != 3 || receipt.Sequence != 3 || !receipt.Durable || !receipt.Acknowledged {
		t.Fatalf("generation-one durable write receipt=%+v err=%v", receipt, err)
	}
	observation, err := ObserveMetadataRecord(next.device, layout, ledger, profile, receipt.Metadata.Block, receipt.Metadata.Page)
	if err != nil || observation.Slot.Mapping.CompletedErases != 1 || observation.Slot.Mapping.PriorPublication != 2 {
		t.Fatalf("mapping lost target generation or prior rank: %+v err=%v", observation, err)
	}
}

func FuzzDurableWriteCutPairs(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 1}, {2, 52}, {3, 0}, {255, 51, 17}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 16 {
			input = input[:16]
		}
		var first, second, payloadByte byte
		if len(input) > 0 {
			first = input[0]
		}
		if len(input) > 1 {
			second = input[1]
		}
		if len(input) > 2 {
			payloadByte = input[2]
		}
		dataKind := first % 4
		dataCut := ftlnandrelocation.Cut{Kind: nandpageprogramcuts.CutKind(dataKind)}
		if dataKind == byte(nandpageprogramcuts.AfterPrefix) {
			dataCut.PrefixBytes = int(second) % metadataRecordPageSize
		}
		writeCut := DurableWriteCut{Data: dataCut}
		if dataKind == byte(nandpageprogramcuts.Complete) {
			mapKind := second % 4
			writeCut.Mapping = ftlnandrelocation.Cut{Kind: nandpageprogramcuts.CutKind(mapKind)}
			if mapKind == byte(nandpageprogramcuts.AfterPrefix) {
				prefix := 0
				if len(input) > 2 {
					prefix = int(payloadByte) % metadataRecordPageSize
				}
				writeCut.Mapping.PrefixBytes = prefix
			}
		}
		recovered, layout, ledger, profile := reopenDurableWriteSeed(t)
		payload := recoveryPage(0x80 | payloadByte&0x7f)
		before := durableMedia(t, recovered)
		next, receipt, err := recovered.Write(0, payload, writeCut)
		if err != nil {
			if !reflect.DeepEqual(next, recovered) || !reflect.DeepEqual(receipt, DurableWriteReceipt{}) || !reflect.DeepEqual(before, durableMedia(t, recovered)) {
				t.Fatalf("refusal exposed a successor: %+v/%+v/%v", next, receipt, err)
			}
			return
		}
		if receipt.DataPhysical != 7 || receipt.DataProgrammed != (dataKind != byte(nandpageprogramcuts.BeforeAccept)) {
			t.Fatalf("data receipt=%+v", receipt)
		}
		if dataKind != byte(nandpageprogramcuts.Complete) {
			if receipt.Metadata != (MetadataSlotAddress{}) || receipt.Sequence != 0 || receipt.Durable || receipt.Acknowledged {
				t.Fatalf("unacknowledged data exposed metadata receipt=%+v", receipt)
			}
		} else {
			wantDurable := writeCut.Mapping.Kind == nandpageprogramcuts.AfterMedia || writeCut.Mapping.Kind == nandpageprogramcuts.Complete
			if receipt.Metadata != (MetadataSlotAddress{Block: 2, Page: 1}) || receipt.Sequence != 4 || receipt.Durable != wantDurable || receipt.Acknowledged != (writeCut.Mapping.Kind == nandpageprogramcuts.Complete) {
				t.Fatalf("mapping receipt=%+v cut=%+v", receipt, writeCut)
			}
		}
		wantRead := recoveryPage(0x12)
		if receipt.Durable {
			wantRead = payload
		}
		read, present, readErr := next.Read(0)
		if readErr != nil || !present || !reflect.DeepEqual(read, wantRead) {
			t.Fatalf("recovered owner=%x/%t/%v want=%x", read, present, readErr, wantRead)
		}
		media := durableMedia(t, next)
		reopened, openErr := ReopenCaptured(media, layout, ledger, profile)
		if openErr != nil || !reflect.DeepEqual(durableMedia(t, reopened), media) {
			t.Fatalf("repeat reopen mismatch: %v", openErr)
		}
	})
}

func reopenDurableWriteSeed(t *testing.T) (RecoveredDevice, ftlmetadatalayout.Layout, ftlallocationretirement.Ledger, nandinservicereadfaults.Profile) {
	t.Helper()
	media, layout, profile := settledRecoveryHistory(t)
	_, ledger, _ := newMetadataStack(t, 4, 8, 2, []int64{0, 2})
	recovered, err := ReopenCaptured(media, layout, ledger, profile)
	if err != nil {
		t.Fatal(err)
	}
	return recovered, layout, ledger, profile
}

func durableMedia(t *testing.T, device RecoveredDevice) ftlnandrelocation.MediaObservation {
	t.Helper()
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	return media
}

func mapCutName(cut ftlnandrelocation.Cut) string {
	return fmt.Sprintf("kind-%d-prefix-%d", cut.Kind, cut.PrefixBytes)
}
