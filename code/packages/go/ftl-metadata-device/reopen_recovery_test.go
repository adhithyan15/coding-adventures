package ftlmetadatadevice

import (
	"errors"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
)

func TestReopenCapturedResumesAndPreservesItsPredecessors(t *testing.T) {
	media, layout, profile := settledRecoveryHistory(t)
	_, ledger, _ := newMetadataStack(t, 4, 8, 2, []int64{0, 2})
	before := cloneMediaObservationForTest(media)
	opened, err := ReopenCaptured(media, layout, ledger, profile)
	if err != nil {
		t.Fatalf("reopen: %v", err)
	}
	got, present, err := opened.Read(0)
	if err != nil || !present || !reflect.DeepEqual(got, recoveryPage(0x12)) {
		t.Fatalf("read recovered owner: present=%t err=%v", present, err)
	}
	got[0] ^= 0xff
	again, present, err := opened.Read(0)
	if err != nil || !present || !reflect.DeepEqual(again, recoveryPage(0x12)) {
		t.Fatal("recovered read result is not detached")
	}

	shorter, receipt, err := opened.ResumeErase(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 0})
	if err != nil || receipt.Released || receipt.Acknowledged {
		t.Fatalf("short retry receipt=%+v err=%v", receipt, err)
	}
	shortMedia, err := shorter.ObserveMedia()
	if err != nil || !shortMedia.Blocks[1].IncompleteErase {
		t.Fatalf("short retry media=%+v err=%v", shortMedia.Blocks[1], err)
	}
	// The returned observation and all earlier values remain independent.
	shortMedia.Blocks[1].Pages[0].Bytes[0] ^= 0xff
	shortMedia, _ = shorter.ObserveMedia()
	if shortMedia.Blocks[1].Pages[0].Bytes[0] != 0xff {
		t.Fatal("media observation aliases recovered device")
	}
	if !reflect.DeepEqual(media, before) {
		t.Fatal("resume changed caller's original capture")
	}

	completed, receipt, err := shorter.ResumeErase(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil || !receipt.Released || receipt.Acknowledged {
		t.Fatalf("lost-ack completion receipt=%+v err=%v", receipt, err)
	}
	completedMedia, err := completed.ObserveMedia()
	if err != nil || completedMedia.Blocks[1].IncompleteErase || completedMedia.Blocks[1].CompletedErases != 1 {
		t.Fatalf("completion media=%+v err=%v", completedMedia.Blocks[1], err)
	}
	if _, _, err := completed.ResumeErase(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia}); !errors.Is(err, ErrNoInterruptedErase) {
		t.Fatalf("second completed retry err=%v", err)
	}
	if _, err := ReopenCaptured(completedMedia, layout, ledger, profile); err != nil {
		t.Fatalf("reopen lost-ack completion: %v", err)
	}
}

func TestReopenCapturedPreservesGuardPrecedenceAndZeroResults(t *testing.T) {
	media, layout, profile := settledRecoveryHistory(t)
	_, ledger, _ := newMetadataStack(t, 4, 8, 2, []int64{0, 2})
	opened, err := ReopenCaptured(media, layout, ledger, profile)
	if err != nil {
		t.Fatal(err)
	}
	invalidCut := ftlnandrelocation.EraseCut{}
	if got, receipt, gotErr := opened.ResumeErase(0, invalidCut); !errors.Is(gotErr, ErrDataReclamationBlockExcluded) || !reflect.DeepEqual(got, opened) || !reflect.DeepEqual(receipt, ftlnandrelocation.EraseReceipt{}) {
		t.Fatalf("metadata refusal must precede cut: %+v/%+v/%v", got, receipt, gotErr)
	}
	if got, receipt, gotErr := opened.ResumeErase(3, invalidCut); !errors.Is(gotErr, ErrNoInterruptedErase) || !reflect.DeepEqual(got, opened) || !reflect.DeepEqual(receipt, ftlnandrelocation.EraseReceipt{}) {
		t.Fatalf("completed target refusal: %+v/%+v/%v", got, receipt, gotErr)
	}
	if got, gotErr := ReopenCaptured(media, ftlmetadatalayout.Layout{}, ledger, profile); !errors.Is(gotErr, ftlmetadatalayout.ErrUnconfigured) || !reflect.DeepEqual(got, RecoveredDevice{}) {
		t.Fatalf("layout precedence/zero: %+v/%v", got, gotErr)
	}
	var badLedger ftlallocationretirement.Ledger
	if got, gotErr := ReopenCaptured(media, layout, badLedger, profile); !errors.Is(gotErr, ftlallocationretirement.ErrUnconfigured) || !reflect.DeepEqual(got, RecoveredDevice{}) {
		t.Fatalf("ledger refusal/zero: %+v/%v", got, gotErr)
	}
	retired, err := ledger.BeginRetirement(1)
	if err != nil {
		t.Fatal(err)
	}
	retired, err = retired.CompleteRetirement(1, ftlallocationretirement.Occupancy{})
	if err != nil {
		t.Fatal(err)
	}
	retiredOpen, err := ReopenCaptured(media, layout, retired, profile)
	if err != nil {
		t.Fatalf("reopen with newly retired target: %v", err)
	}
	if got, receipt, gotErr := retiredOpen.ResumeErase(1, invalidCut); !errors.Is(gotErr, ErrDataReclamationBlockExcluded) || !reflect.DeepEqual(got, retiredOpen) || !reflect.DeepEqual(receipt, ftlnandrelocation.EraseReceipt{}) {
		t.Fatalf("retirement fence must precede cut: %+v/%+v/%v", got, receipt, gotErr)
	}
}

func TestReopenCapturedKeepsMultipleInterruptedTargetsIndependent(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 6, 12, 2, []int64{0, 2})
	device := newMetadataDevice(t, 1, 12, 2)
	for index := 0; index < 6; index++ {
		var err error
		device, _, err = WriteData(device, layout, ledger, 0, recoveryPage(byte(0x40+index)), completeCut())
		if err != nil {
			t.Fatalf("seed live page %d: %v", index, err)
		}
	}
	// The current owner is page 9, leaving blocks 1 and 3 wholly stale.
	mapping := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 0, Physical: 9}
	device, _, err := ProgramMetadataSlot(device, layout, ledger, profile, 0, 0, mapping, completeCut())
	if err != nil {
		t.Fatal(err)
	}
	for index, block := range []int64{1, 3} {
		intent := ftleraseroleevidence.RetainedIntent{Sequence: uint64(index + 2), Block: block, Stale: []bool{true, true}}
		metadataBlock, metadataPage := int64(0), int64(1)
		if index == 1 {
			metadataBlock, metadataPage = 2, 0
		}
		device, _, err = ProgramEraseIntentSlot(device, layout, ledger, profile, metadataBlock, metadataPage, intent, completeCut())
		if err != nil {
			t.Fatalf("program intent for block %d: %v", block, err)
		}
	}
	for _, block := range []int64{1, 3} {
		device, _, err = device.EraseBlock(block, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
		if err != nil {
			t.Fatalf("interrupt erase block %d: %v", block, err)
		}
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	opened, err := ReopenCaptured(media, layout, ledger, profile)
	if err != nil {
		t.Fatalf("reopen two-target image: %v", err)
	}
	state, err := opened.ObserveMedia()
	if err != nil || !state.Blocks[1].IncompleteErase || !state.Blocks[3].IncompleteErase {
		t.Fatalf("recovered target flags=%v/%v err=%v", state.Blocks[1].IncompleteErase, state.Blocks[3].IncompleteErase, err)
	}
	read, present, err := opened.Read(0)
	if err != nil || !present || !reflect.DeepEqual(read, recoveryPage(0x45)) {
		t.Fatalf("owner read after reopen: present=%t err=%v", present, err)
	}
	one, _, err := opened.ResumeErase(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil {
		t.Fatalf("complete first target: %v", err)
	}
	state, _ = one.ObserveMedia()
	if state.Blocks[1].IncompleteErase || !state.Blocks[3].IncompleteErase {
		t.Fatalf("first resume changed wrong target flags: %v/%v", state.Blocks[1].IncompleteErase, state.Blocks[3].IncompleteErase)
	}
	two, _, err := one.ResumeErase(3, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil {
		t.Fatalf("complete second target: %v", err)
	}
	state, _ = two.ObserveMedia()
	if state.Blocks[1].IncompleteErase || state.Blocks[3].IncompleteErase || state.Blocks[1].CompletedErases != 1 || state.Blocks[3].CompletedErases != 1 {
		t.Fatalf("both target outcomes=%+v/%+v", state.Blocks[1], state.Blocks[3])
	}
}

func TestReopenCapturedRequiresUnavailableDataBlocksToBeFenced(t *testing.T) {
	media, layout, _ := settledRecoveryHistoryVariant(t, 1, false, true, 0x10)
	_, ledger, _ := newMetadataStack(t, 4, 8, 2, []int64{0, 2})
	profile, err := nandinservicereadfaults.New(4, 2)
	if err != nil {
		t.Fatal(err)
	}
	profile, err = profile.MarkUnavailable(3)
	if err != nil {
		t.Fatal(err)
	}
	if got, gotErr := ReopenCaptured(media, layout, ledger, profile); !errors.Is(gotErr, ErrUnfencedUnavailableBlock) || !reflect.DeepEqual(got, RecoveredDevice{}) {
		t.Fatalf("unfenced unavailable block: %+v/%v", got, gotErr)
	}
	var blockErr UnfencedUnavailableBlockError
	_, gotErr := ReopenCaptured(media, layout, ledger, profile)
	if !errors.As(gotErr, &blockErr) || blockErr.Block != 3 {
		t.Fatalf("unavailable block identity=%+v err=%v", blockErr, gotErr)
	}
	retired, err := ledger.BeginRetirement(3)
	if err != nil {
		t.Fatal(err)
	}
	retired, err = retired.CompleteRetirement(3, ftlallocationretirement.Occupancy{})
	if err != nil {
		t.Fatal(err)
	}
	opened, err := ReopenCaptured(media, layout, retired, profile)
	if err != nil {
		t.Fatalf("fenced unavailable empty data block: %v", err)
	}
	if _, present, err := opened.Read(0); err != nil || present {
		t.Fatalf("durably lost owner read: present=%t err=%v", present, err)
	}
}

func TestReopenCapturedSeededRestoredStateModel(t *testing.T) {
	for sample := 0; sample < 128; sample++ {
		mode := byte(sample*53 + sample/5)
		prefix := int((mode >> 2) & 1)
		complete := mode&1 != 0
		includeLoss := mode&2 != 0
		media, layout, profile := settledRecoveryHistoryVariant(t, prefix, complete, includeLoss, byte(sample))
		_, ledger, _ := newMetadataStack(t, 4, 8, 2, []int64{0, 2})
		prepared, prepareErr := PrepareCapturedRecovery(media, layout, profile)
		got, gotErr := ReopenCaptured(media, layout, ledger, profile)
		if prepareErr != nil {
			if gotErr == nil || gotErr.Error() != prepareErr.Error() || !reflect.DeepEqual(got, RecoveredDevice{}) {
				t.Fatalf("sample=%d preparation refusal changed: %v / %v", sample, gotErr, prepareErr)
			}
			continue
		}
		if gotErr != nil {
			t.Fatalf("sample=%d reopen: %v", sample, gotErr)
		}
		expectedRaw, err := ftlnandrelocation.RestoreWithInterruptedErases(media, prepared.PageMap)
		if err != nil {
			t.Fatalf("sample=%d independent lower restore: %v", sample, err)
		}
		wantMedia, _ := expectedRaw.ObserveMedia()
		gotMedia, _ := got.ObserveMedia()
		if !reflect.DeepEqual(gotMedia, wantMedia) {
			t.Fatalf("sample=%d reopened media differs from settled restore", sample)
		}
		for logical, physical := range prepared.PageMap.LogicalToPhysical {
			wantBytes, wantPresent, wantErr := expectedRaw.Read(int64(logical))
			gotBytes, gotPresent, gotReadErr := got.Read(int64(logical))
			if !reflect.DeepEqual(gotBytes, wantBytes) || gotPresent != wantPresent || (gotReadErr == nil) != (wantErr == nil) {
				t.Fatalf("sample=%d logical=%d physical=%d read=%x/%t/%v want=%x/%t/%v", sample, logical, physical, gotBytes, gotPresent, gotReadErr, wantBytes, wantPresent, wantErr)
			}
		}
		if !complete {
			cut := ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: (sample + 1) % 2}
			wantNext, wantReceipt, wantErr := expectedRaw.EraseBlock(1, cut)
			gotNext, gotReceipt, gotResumeErr := got.ResumeErase(1, cut)
			if gotResumeErr != wantErr || gotReceipt != wantReceipt {
				t.Fatalf("sample=%d resume=%+v/%v want=%+v/%v", sample, gotReceipt, gotResumeErr, wantReceipt, wantErr)
			}
			wantNextMedia, _ := wantNext.ObserveMedia()
			gotNextMedia, _ := gotNext.ObserveMedia()
			if !reflect.DeepEqual(gotNextMedia, wantNextMedia) {
				t.Fatalf("sample=%d resumed media differs from raw retry", sample)
			}
		}
	}
}

func FuzzReopenCapturedRecoveryHistories(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 1}, {2, 4, 8}, {3, 7, 11, 19}, {255, 2, 1}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 16 {
			input = input[:16]
		}
		var mode byte
		if len(input) > 0 {
			mode = input[0]
		}
		prefix := int((mode >> 2) & 1)
		media, layout, profile := settledRecoveryHistoryVariant(t, prefix, mode&1 != 0, mode&2 != 0, byte(mode^byte(len(input))))
		_, ledger, _ := newMetadataStack(t, 4, 8, 2, []int64{0, 2})
		prepared, prepareErr := PrepareCapturedRecovery(media, layout, profile)
		got, gotErr := ReopenCaptured(media, layout, ledger, profile)
		if prepareErr != nil {
			if gotErr == nil || gotErr.Error() != prepareErr.Error() || !reflect.DeepEqual(got, RecoveredDevice{}) {
				t.Fatalf("preparation refusal mismatch: %v/%v", gotErr, prepareErr)
			}
			return
		}
		if gotErr != nil {
			t.Fatalf("reopen refusal: %v", gotErr)
		}
		raw, err := ftlnandrelocation.RestoreWithInterruptedErases(media, prepared.PageMap)
		if err != nil {
			t.Fatal(err)
		}
		want, _ := raw.ObserveMedia()
		observed, _ := got.ObserveMedia()
		if !reflect.DeepEqual(observed, want) {
			t.Fatal("reopened media differs from composed raw restore")
		}
		if !modeOdd(input) {
			return
		}
		if !media.Blocks[1].IncompleteErase {
			if gotNext, receipt, gotErr := got.ResumeErase(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia}); !errors.Is(gotErr, ErrNoInterruptedErase) || !reflect.DeepEqual(gotNext, got) || !reflect.DeepEqual(receipt, ftlnandrelocation.EraseReceipt{}) {
				t.Fatalf("completed target retry=%+v/%+v/%v", gotNext, receipt, gotErr)
			}
			return
		}
		cut := ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: int(mode & 1)}
		wantNext, receipt, wantErr := raw.EraseBlock(1, cut)
		gotNext, gotReceipt, gotErr := got.ResumeErase(1, cut)
		if gotErr != wantErr || gotReceipt != receipt {
			t.Fatalf("retry receipt/error=%+v/%v want=%+v/%v", gotReceipt, gotErr, receipt, wantErr)
		}
		want, _ = wantNext.ObserveMedia()
		observed, _ = gotNext.ObserveMedia()
		if !reflect.DeepEqual(observed, want) {
			t.Fatal("resume result differs from raw erase transition")
		}
	})
}

func modeOdd(input []byte) bool { return len(input) > 0 && input[0]&8 != 0 }
