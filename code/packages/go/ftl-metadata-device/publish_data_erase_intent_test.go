package ftlmetadatadevice

import (
	"math/rand"
	"reflect"
	"strconv"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftleraseintentselector "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-intent-selector"
	ftleraseroleevidence "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-erase-role-evidence"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatarecordreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-reader"
	ftlmetadatarecordslot "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-record-slot"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlprotectederaseintent "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-protected-erase-intent"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func freshPublishTarget(t *testing.T, stalePages []int64) (ftlnandrelocation.Device, ftlmetadatalayout.Layout, ftlallocationretirement.Ledger, nandinservicereadfaults.Profile) {
	t.Helper()
	layout, ledger, profile := newMetadataStack(t, 3, 6, 2, []int64{1})
	device := newIntentDevice(t)
	for _, page := range stalePages {
		device = programUnownedIntentPageForTest(t, device, 0, page)
	}
	return device, layout, ledger, profile
}

func programCapturedIntent(t *testing.T, device ftlnandrelocation.Device, layout ftlmetadatalayout.Layout, ledger ftlallocationretirement.Ledger, profile nandinservicereadfaults.Profile, page int64, intent ftleraseroleevidence.RetainedIntent, cut nandpageprogramcuts.Cut) ftlnandrelocation.Device {
	t.Helper()
	next, _, err := ProgramEraseIntentSlot(device, layout, ledger, profile, 1, page, intent, ftlnandrelocation.Cut(cut))
	if err != nil {
		t.Fatalf("program intent at metadata page %d: %v", page, err)
	}
	return next
}

func publishProgramCuts() []nandpageprogramcuts.Cut {
	return observationCuts()
}

func TestPublishDataEraseIntentEveryProgramCutAndRestart(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 3, 6, 2, []int64{1})
	cuts := publishProgramCuts()
	if len(cuts) != 56 {
		t.Fatalf("program cut set=%d; want all 56 cuts", len(cuts))
	}
	for _, cut := range cuts {
		t.Run(strconv.Itoa(int(cut.Kind))+"-"+strconv.Itoa(cut.PrefixBytes), func(t *testing.T) {
			device, _, _, _ := freshPublishTarget(t, []int64{0})
			before := device.Snapshot()
			capture, err := device.CaptureEraseIntent(0, 1)
			if err != nil {
				t.Fatal(err)
			}
			wantDevice, wantReceipt, err := ProgramEraseIntentSlot(device, layout, ledger, profile, 1, 0, capture, ftlnandrelocation.Cut(cut))
			if err != nil {
				t.Fatalf("direct raw model program: %v", err)
			}
			gotDevice, got, err := PublishDataEraseIntent(device, layout, ledger, profile, 0, ftlnandrelocation.Cut(cut))
			wantDurable := cut.Kind == nandpageprogramcuts.AfterMedia || cut.Kind == nandpageprogramcuts.Complete
			want := EraseIntentPublication{Metadata: MetadataSlotAddress{Block: 1, Page: 0}, Sequence: 1, Durable: wantDurable, Program: wantReceipt}
			if err != nil || got != want || !sameSnapshot(gotDevice.Snapshot(), wantDevice.Snapshot()) {
				t.Fatalf("cut=%+v publish=%+v/%v; direct model=%+v", cut, got, err, want)
			}
			if !sameSnapshot(device.Snapshot(), before) {
				t.Fatalf("cut=%+v mutated retained input device", cut)
			}
			state, observeErr := ObserveMetadataRecord(gotDevice, layout, ledger, profile, 1, 0)
			wantState := ftlmappingrecordpage.Spent
			if cut.Kind == nandpageprogramcuts.BeforeAccept {
				wantState = ftlmappingrecordpage.Erased
			} else if wantDurable {
				wantState = ftlmappingrecordpage.Committed
			}
			if observeErr != nil || state.Slot.State != wantState || state.Slot.Family != func() ftlmetadatarecordslot.Family {
				if wantDurable {
					return ftlmetadatarecordslot.EraseIntent
				}
				return ftlmetadatarecordslot.NoRecord
			}() {
				t.Fatalf("cut=%+v installed slot=%+v/%v want state=%v", cut, state, observeErr, wantState)
			}

			retryDevice, retry, retryErr := PublishDataEraseIntent(gotDevice, layout, ledger, profile, 0, completeProgramCut())
			if retryErr != nil {
				t.Fatalf("cut=%+v retry: %v", cut, retryErr)
			}
			if wantDurable {
				wantRetry := EraseIntentPublication{Metadata: MetadataSlotAddress{Block: 1, Page: 0}, Sequence: 1, Durable: true, Reused: true}
				if retry != wantRetry || !sameSnapshot(retryDevice.Snapshot(), gotDevice.Snapshot()) {
					t.Fatalf("cut=%+v durable retry=%+v want %+v", cut, retry, wantRetry)
				}
			} else {
				page := int64(0)
				if cut.Kind == nandpageprogramcuts.AfterPrefix {
					page = 1
				}
				if retry.Metadata != (MetadataSlotAddress{Block: 1, Page: page}) || retry.Sequence != 1 || !retry.Durable || retry.Reused || !retry.Program.Programmed || !retry.Program.Acknowledged {
					t.Fatalf("cut=%+v spent/reusable retry=%+v", cut, retry)
				}
			}
			window, windowErr := ReadAppendOnlyMetadataWindow(retryDevice, layout, ledger, profile)
			if windowErr != nil || len(window.Accepted) != 1 || window.Accepted[0].Slot.Family != ftlmetadatarecordslot.EraseIntent {
				t.Fatalf("cut=%+v restarted window=%+v/%v", cut, window, windowErr)
			}
		})
	}
}

func TestPublishDataEraseIntentReusesLostAcknowledgementThenFencedErase(t *testing.T) {
	device, layout, ledger, profile := freshPublishTarget(t, []int64{0})
	first, publication, err := PublishDataEraseIntent(device, layout, ledger, profile, 0, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia})
	wantFirst := EraseIntentPublication{
		Metadata: MetadataSlotAddress{Block: 1, Page: 0}, Sequence: 1, Durable: true,
		Program: ftlnandrelocation.UnownedProgramReceipt{Physical: 2, Programmed: true},
	}
	if err != nil || publication != wantFirst {
		t.Fatalf("after-media publication=%+v/%v want %+v", publication, err, wantFirst)
	}
	beforeRetry := first.Snapshot()
	recovered, retry, err := PublishDataEraseIntent(first, layout, ledger, profile, 0, ftlnandrelocation.Cut{Kind: 255})
	wantRetry := EraseIntentPublication{Metadata: MetadataSlotAddress{Block: 1, Page: 0}, Sequence: 1, Durable: true, Reused: true}
	if err != nil || retry != wantRetry || !sameSnapshot(recovered.Snapshot(), beforeRetry) {
		t.Fatalf("lost-ack restart=%+v/%v want %+v and no program", retry, err, wantRetry)
	}
	window, err := ReadAppendOnlyMetadataWindow(recovered, layout, ledger, profile)
	if err != nil || len(window.Accepted) != 1 {
		t.Fatalf("restart scan=%+v/%v", window, err)
	}
	beforeErase := recovered.Snapshot()
	erased, receipt, err := StartDataEraseWithIntent(recovered, layout, ledger, profile, window.Accepted, 0, 1, completeEraseCut())
	if err != nil || !receipt.Released || !receipt.Acknowledged || erased.ReclamationSnapshot().Blocks[0].CompletedErases != 1 {
		t.Fatalf("recovered authority erase receipt=%+v/%v", receipt, err)
	}
	if !sameSnapshot(recovered.Snapshot(), beforeErase) {
		t.Fatal("fenced erase changed retained publication value")
	}
}

func TestPublishDataEraseIntentUsesCurrentWindowAndSequence(t *testing.T) {
	device, layout, ledger, profile := freshPublishTarget(t, []int64{0})
	device, _ = programWindowMapping(t, device, layout, ledger, profile, 1, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	got, publication, err := PublishDataEraseIntent(device, layout, ledger, profile, 0, completeProgramCut())
	if err != nil || publication != (EraseIntentPublication{Metadata: MetadataSlotAddress{Block: 1, Page: 1}, Sequence: 2, Durable: true, Program: ftlnandrelocation.UnownedProgramReceipt{Physical: 3, Programmed: true, Acknowledged: true}}) {
		t.Fatalf("mapping-sequence advancement publication=%+v/%v", publication, err)
	}
	window, err := ReadAppendOnlyMetadataWindow(got, layout, ledger, profile)
	if err != nil || len(window.Accepted) != 2 {
		t.Fatalf("mixed mapping+intent window=%+v/%v", window, err)
	}
	if window.Accepted[0].Slot.Family != ftlmetadatarecordslot.Mapping || window.Accepted[0].Slot.Mapping.Sequence != 1 || window.Accepted[1].Slot.Family != ftlmetadatarecordslot.EraseIntent || window.Accepted[1].Slot.EraseIntent.Sequence != 2 {
		t.Fatalf("mixed window did not preserve sequence order: %+v", window.Accepted)
	}
}

func TestPublishDataEraseIntentRetiresOldGenerationAuthority(t *testing.T) {
	device, layout, ledger, profile := freshPublishTarget(t, []int64{0})
	oldCapture, err := device.CaptureEraseIntent(0, 1)
	if err != nil {
		t.Fatal(err)
	}
	device = programCapturedIntent(t, device, layout, ledger, profile, 0, oldCapture, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	device, receipt, err := device.EraseBlock(0, completeEraseCut())
	if err != nil || !receipt.Released || device.ReclamationSnapshot().Blocks[0].CompletedErases != 1 {
		t.Fatalf("advance target generation receipt=%+v err=%v", receipt, err)
	}
	device = programUnownedIntentPageForTest(t, device, 0, 0)
	current, err := device.CaptureEraseIntent(0, 2)
	if err != nil || current.CompletedErases != 1 {
		t.Fatalf("new-generation capture=%+v/%v", current, err)
	}
	got, publication, err := PublishDataEraseIntent(device, layout, ledger, profile, 0, completeProgramCut())
	if err != nil || publication != (EraseIntentPublication{Metadata: MetadataSlotAddress{Block: 1, Page: 1}, Sequence: 2, Durable: true, Program: ftlnandrelocation.UnownedProgramReceipt{Physical: 3, Programmed: true, Acknowledged: true}}) {
		t.Fatalf("old-generation intent should lead to a fresh append=%+v/%v", publication, err)
	}
	observation, err := ObserveMetadataRecord(got, layout, ledger, profile, 1, 1)
	if err != nil || observation.Slot.EraseIntent.Sequence != 2 || observation.Slot.EraseIntent.CompletedErases != 1 || observation.CompletedErases != 0 {
		t.Fatalf("new target generation intent=%+v/%v", observation, err)
	}
}

func TestPublishDataEraseIntentRejectsAmbiguousAndStaleRoles(t *testing.T) {
	t.Run("ambiguous", func(t *testing.T) {
		device, layout, ledger, profile := freshPublishTarget(t, []int64{0})
		first, err := device.CaptureEraseIntent(0, 1)
		if err != nil {
			t.Fatal(err)
		}
		device = programCapturedIntent(t, device, layout, ledger, profile, 0, first, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		second, err := device.CaptureEraseIntent(0, 2)
		if err != nil {
			t.Fatal(err)
		}
		second.Stale[1] = true
		device = programCapturedIntent(t, device, layout, ledger, profile, 1, second, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		before := device.Snapshot()
		got, publication, err := PublishDataEraseIntent(device, layout, ledger, profile, 0, completeProgramCut())
		if err != ftleraseintentselector.ErrAmbiguousIntent || publication != (EraseIntentPublication{}) || !sameSnapshot(got.Snapshot(), before) {
			t.Fatalf("ambiguous authority=%+v/%v", publication, err)
		}
	})
	t.Run("stale roles", func(t *testing.T) {
		device, layout, ledger, profile := freshPublishTarget(t, []int64{0})
		intent, err := device.CaptureEraseIntent(0, 1)
		if err != nil {
			t.Fatal(err)
		}
		intent.Stale[0] = false
		intent.Stale[1] = true
		device = programCapturedIntent(t, device, layout, ledger, profile, 0, intent, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		before := device.Snapshot()
		got, publication, err := PublishDataEraseIntent(device, layout, ledger, profile, 0, completeProgramCut())
		if err != ftlprotectederaseintent.ErrStaleMaskMismatch || publication != (EraseIntentPublication{}) || !sameSnapshot(got.Snapshot(), before) {
			t.Fatalf("stale authority=%+v/%v", publication, err)
		}
	})
}

func TestPublishDataEraseIntentWindowFullAndCapturePrecedence(t *testing.T) {
	device, layout, ledger, profile := freshPublishTarget(t, []int64{0})
	device, _ = programWindowMapping(t, device, layout, ledger, profile, 1, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	device, _ = programWindowMapping(t, device, layout, ledger, profile, 1, 1, 2, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	before := device.Snapshot()
	got, publication, err := PublishDataEraseIntent(device, layout, ledger, profile, 0, completeProgramCut())
	if err != ErrMetadataWindowFull || publication != (EraseIntentPublication{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("full window=%+v/%v want zero/window-full", publication, err)
	}

	noStale, noLayout, noLedger, noProfile := freshPublishTarget(t, nil)
	noStale, _ = programWindowMapping(t, noStale, noLayout, noLedger, noProfile, 1, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	noStale, _ = programWindowMapping(t, noStale, noLayout, noLedger, noProfile, 1, 1, 2, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	before = noStale.Snapshot()
	got, publication, err = PublishDataEraseIntent(noStale, noLayout, noLedger, noProfile, 0, ftlnandrelocation.Cut{Kind: 255})
	if err != ftlnandrelocation.ErrIneligibleBlock || publication != (EraseIntentPublication{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("capture must precede full-window refusal: %+v/%v", publication, err)
	}
}

func TestPublishDataEraseIntentPolicyAndReadPrecedence(t *testing.T) {
	device, layout, ledger, profile := freshPublishTarget(t, []int64{0})
	unavailable, err := profile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	retired, err := ledger.BeginRetirement(0)
	if err != nil {
		t.Fatal(err)
	}
	before := device.Snapshot()
	got, publication, gotErr := PublishDataEraseIntent(device, layout, retired, unavailable, 0, ftlnandrelocation.Cut{Kind: 255})
	if gotErr != ErrDataReclamationBlockExcluded || publication != (EraseIntentPublication{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("target policy should precede unreadable metadata: %+v/%v", publication, gotErr)
	}
	got, publication, gotErr = PublishDataEraseIntent(device, layout, ledger, unavailable, 0, completeProgramCut())
	if gotErr != nandinservicereadfaults.ErrBlockUnavailable || publication != (EraseIntentPublication{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("append-window read failure=%+v/%v", publication, gotErr)
	}
	noStale, noStaleLayout, noStaleLedger, noStaleProfile := freshPublishTarget(t, nil)
	before = noStale.Snapshot()
	got, publication, gotErr = PublishDataEraseIntent(noStale, noStaleLayout, noStaleLedger, noStaleProfile, 0, ftlnandrelocation.Cut{Kind: 255})
	if gotErr != ftlnandrelocation.ErrIneligibleBlock || publication != (EraseIntentPublication{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("missing intent must preserve target capture refusal: %+v/%v", publication, gotErr)
	}
}

func TestSeededPublishDataEraseIntentMatchesLowerProgram(t *testing.T) {
	random := rand.New(rand.NewSource(0x5e3b3c5b))
	for trial := 0; trial < 128; trial++ {
		device, layout, ledger, profile := freshPublishTarget(t, []int64{int64(random.Intn(2))})
		prefix := random.Intn(3)
		for sequence := 1; sequence <= prefix; sequence++ {
			device, _ = programWindowMapping(t, device, layout, ledger, profile, 1, int64(sequence-1), uint64(sequence), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		}
		cut := publishCutFromByte(byte(random.Intn(4)), random.Intn(53))
		before := device.Snapshot()
		if prefix == 2 {
			gotDevice, publication, err := PublishDataEraseIntent(device, layout, ledger, profile, 0, ftlnandrelocation.Cut(cut))
			if err != ErrMetadataWindowFull || publication != (EraseIntentPublication{}) || !sameSnapshot(gotDevice.Snapshot(), before) {
				t.Fatalf("trial %d full-window result=%+v/%v", trial, publication, err)
			}
			continue
		}
		sequence := uint64(prefix + 1)
		capture, err := device.CaptureEraseIntent(0, sequence)
		if err != nil {
			t.Fatalf("trial %d capture: %v", trial, err)
		}
		wantDevice, wantReceipt, err := ProgramEraseIntentSlot(device, layout, ledger, profile, 1, int64(prefix), capture, ftlnandrelocation.Cut(cut))
		if err != nil {
			t.Fatalf("trial %d reference program: %v", trial, err)
		}
		gotDevice, publication, err := PublishDataEraseIntent(device, layout, ledger, profile, 0, ftlnandrelocation.Cut(cut))
		want := EraseIntentPublication{Metadata: MetadataSlotAddress{Block: 1, Page: int64(prefix)}, Sequence: sequence, Durable: cut.Kind == nandpageprogramcuts.AfterMedia || cut.Kind == nandpageprogramcuts.Complete, Program: wantReceipt}
		if err != nil || publication != want || !sameSnapshot(gotDevice.Snapshot(), wantDevice.Snapshot()) || !sameSnapshot(device.Snapshot(), before) {
			t.Fatalf("trial %d publication=%+v/%v want=%+v", trial, publication, err, want)
		}
	}
}

func FuzzPublishDataEraseIntentBounded(f *testing.F) {
	for _, seed := range [][]byte{{}, {0}, {1, 0}, {1, 2, 3}, {2, 1, 0xff}, {0xff, 2, 52}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 32 {
			raw = raw[:32]
		}
		page := int64(0)
		if len(raw) > 0 && raw[0]&1 != 0 {
			page = 1
		}
		device, layout, ledger, profile := freshPublishTarget(t, []int64{page})
		prefix := 0
		if len(raw) > 1 {
			prefix = int(raw[1] % 3)
		}
		for sequence := 1; sequence <= prefix; sequence++ {
			device, _ = programWindowMapping(t, device, layout, ledger, profile, 1, int64(sequence-1), uint64(sequence), nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
		}
		mode, prefixBytes := byte(0), 0
		if len(raw) > 2 {
			mode = raw[2] % 4
		}
		if len(raw) > 3 {
			prefixBytes = int(raw[3] % 53)
		}
		cut := publishCutFromByte(mode, prefixBytes)
		before := device.Snapshot()
		gotDevice, publication, err := PublishDataEraseIntent(device, layout, ledger, profile, 0, ftlnandrelocation.Cut(cut))
		if prefix == 2 {
			if err != ErrMetadataWindowFull || publication != (EraseIntentPublication{}) || !sameSnapshot(gotDevice.Snapshot(), before) {
				t.Fatalf("raw=%x full publication=%+v/%v", raw, publication, err)
			}
			return
		}
		sequence := uint64(prefix + 1)
		capture, captureErr := device.CaptureEraseIntent(0, sequence)
		if captureErr != nil {
			t.Fatal(captureErr)
		}
		wantDevice, wantReceipt, programErr := ProgramEraseIntentSlot(device, layout, ledger, profile, 1, int64(prefix), capture, ftlnandrelocation.Cut(cut))
		if programErr != nil {
			t.Fatal(programErr)
		}
		want := EraseIntentPublication{Metadata: MetadataSlotAddress{Block: 1, Page: int64(prefix)}, Sequence: sequence, Durable: cut.Kind == nandpageprogramcuts.AfterMedia || cut.Kind == nandpageprogramcuts.Complete, Program: wantReceipt}
		if err != nil || publication != want || !sameSnapshot(gotDevice.Snapshot(), wantDevice.Snapshot()) || !sameSnapshot(device.Snapshot(), before) {
			t.Fatalf("raw=%x publication=%+v/%v want=%+v", raw, publication, err, want)
		}
	})
}

func publishCutFromByte(mode byte, prefix int) nandpageprogramcuts.Cut {
	switch mode % 4 {
	case 0:
		return nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.BeforeAccept}
	case 1:
		return nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix}
	case 2:
		return nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}
	default:
		return nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}
	}
}

func TestPublishDataEraseIntentRestoredSequencePreflightAndReuse(t *testing.T) {
	max := ^uint64(0)
	device, layout, ledger, profile := freshPublishTarget(t, []int64{0})
	before := device.Snapshot()
	cursor := restoredCursorForSequence(t, max)
	window := MetadataAppendWindow{Cursor: cursor, Next: MetadataSlotAddress{Block: 1, Page: 0}, HasNext: true}
	if got, receipt, err := publishDataEraseIntentWithWindow(device, layout, ledger, profile, window, 0, completeProgramCut()); err != ftlmetadatareplayorder.ErrSequenceExhausted || !reflect.DeepEqual(got.Snapshot(), before) || receipt != (EraseIntentPublication{}) {
		t.Fatalf("max-rank fresh intent must refuse before capture/program: receipt=%+v err=%v", receipt, err)
	}
	if !sameSnapshot(device.Snapshot(), before) {
		t.Fatal("max-rank refusal changed full physical media or counters")
	}

	window.Cursor = restoredCursorForSequence(t, max-1)
	next, receipt, err := publishDataEraseIntentWithWindow(device, layout, ledger, profile, window, 0, completeProgramCut())
	if err != nil || receipt.Sequence != max || !receipt.Durable || receipt.Reused {
		t.Fatalf("penultimate rank should publish MaxUint64: receipt=%+v err=%v", receipt, err)
	}
	observation, err := ObserveMetadataRecord(next, layout, ledger, profile, receipt.Metadata.Block, receipt.Metadata.Page)
	if err != nil || observation.Slot.EraseIntent.Sequence != max {
		t.Fatalf("published rank=%+v err=%v", observation, err)
	}

	// A complete existing authority is reused before the checked successor,
	// even when the checkpoint cursor is already at MaxUint64.
	reuseDevice, reuseLayout, reuseLedger, reuseProfile := freshPublishTarget(t, []int64{0})
	capture, err := reuseDevice.CaptureEraseIntent(0, 1)
	if err != nil {
		t.Fatal(err)
	}
	reuseDevice = programCapturedIntent(t, reuseDevice, reuseLayout, reuseLedger, reuseProfile, 0, ftleraseroleevidence.RetainedIntent{
		Sequence: 1, Block: capture.Block, CompletedErases: capture.CompletedErases, Stale: append([]bool(nil), capture.Stale...),
	}, completeProgramCut())
	accepted, err := ObserveMetadataRecord(reuseDevice, reuseLayout, reuseLedger, reuseProfile, 1, 0)
	if err != nil {
		t.Fatal(err)
	}
	reuseWindow := MetadataAppendWindow{Accepted: []ftlmetadatarecordreader.Observation{accepted}, Cursor: restoredCursorForSequence(t, max), Next: MetadataSlotAddress{Block: 1, Page: 1}, HasNext: true}
	unchanged := reuseDevice.Snapshot()
	reused, publication, err := publishDataEraseIntentWithWindow(reuseDevice, reuseLayout, reuseLedger, reuseProfile, reuseWindow, 0, completeProgramCut())
	if err != nil || !publication.Reused || publication.Sequence != 1 || !sameSnapshot(reused.Snapshot(), unchanged) {
		t.Fatalf("existing authority must be reused at maximum cursor: %+v err=%v", publication, err)
	}

	conflicting := accepted
	conflicting.Slot.EraseIntent.Stale = append([]bool(nil), accepted.Slot.EraseIntent.Stale...)
	conflicting.Slot.EraseIntent.Stale[0] = !conflicting.Slot.EraseIntent.Stale[0]
	conflictWindow := reuseWindow
	conflictWindow.Accepted = []ftlmetadatarecordreader.Observation{conflicting}
	if got, receipt, conflictErr := publishDataEraseIntentWithWindow(reuseDevice, reuseLayout, reuseLedger, reuseProfile, conflictWindow, 0, completeProgramCut()); conflictErr == nil || conflictErr == ftlmetadatareplayorder.ErrSequenceExhausted || receipt != (EraseIntentPublication{}) || !sameSnapshot(got.Snapshot(), unchanged) {
		t.Fatalf("conflicting authority must precede sequence exhaustion: %+v err=%v", receipt, conflictErr)
	}
}

func TestDurableWriteRestoredSequencePreflightBeforeData(t *testing.T) {
	max := ^uint64(0)
	recovered, _, _, _ := reopenDurableWriteSeed(t)
	window, err := ReadAppendOnlyMetadataWindow(recovered.device, recovered.layout, recovered.ledger, recovered.profile)
	if err != nil || !window.HasNext {
		t.Fatalf("seed append window=%+v err=%v", window, err)
	}
	before := recovered.device.Snapshot()
	window.Cursor = restoredCursorForSequence(t, max)
	cut := DurableWriteCut{Data: completeCut(), Mapping: completeCut()}
	if raw, receipt, gotErr := recovered.writeWithAdmittedWindow(window, 0, recoveryPage(0x6f), cut); gotErr != ftlmetadatareplayorder.ErrSequenceExhausted || !reflect.DeepEqual(raw.Snapshot(), before) || receipt != (DurableWriteReceipt{}) {
		t.Fatalf("max-rank write must refuse before data mutation: receipt=%+v err=%v", receipt, gotErr)
	}
	for _, dataCut := range []ftlnandrelocation.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: metadataRecordPageSize - 1},
		{Kind: nandpageprogramcuts.AfterMedia},
		{Kind: nandpageprogramcuts.Complete},
	} {
		invalid := DurableWriteCut{Data: dataCut, Mapping: completeCut()}
		if raw, receipt, gotErr := recovered.writeWithAdmittedWindow(window, -1, []byte{0x12}, invalid); gotErr != ftlmetadatareplayorder.ErrSequenceExhausted || !reflect.DeepEqual(raw.Snapshot(), before) || receipt != (DurableWriteReceipt{}) {
			t.Fatalf("max-rank write must precede lower validation/cut: cut=%+v receipt=%+v err=%v", dataCut, receipt, gotErr)
		}
	}
	if raw, receipt, gotErr := recovered.writeWithAdmittedWindow(MetadataAppendWindow{Cursor: window.Cursor}, 0, recoveryPage(0x6f), DurableWriteCut{Data: completeCut()}); gotErr != ErrMetadataWindowFull || !reflect.DeepEqual(raw.Snapshot(), before) || receipt != (DurableWriteReceipt{}) {
		t.Fatalf("full window must precede exhausted cursor: receipt=%+v err=%v", receipt, gotErr)
	}
	if !sameSnapshot(recovered.device.Snapshot(), before) {
		t.Fatal("sequence exhaustion changed complete NAND image or counters")
	}

	window.Cursor = restoredCursorForSequence(t, max-1)
	raw, receipt, err := recovered.writeWithAdmittedWindow(window, 0, recoveryPage(0x6f), cut)
	if err != nil || receipt.Sequence != max || !receipt.Durable || !receipt.Acknowledged {
		t.Fatalf("penultimate cursor should emit MaxUint64: receipt=%+v err=%v", receipt, err)
	}
	observation, err := ObserveMetadataRecord(raw, recovered.layout, recovered.ledger, recovered.profile, receipt.Metadata.Block, receipt.Metadata.Page)
	if err != nil || observation.Slot.Mapping.Sequence != max {
		t.Fatalf("mapping rank=%+v err=%v", observation, err)
	}
}

func restoredCursorForSequence(t *testing.T, sequence uint64) ftlmetadatareplayorder.Cursor {
	t.Helper()
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: sequence, Logical: 0, Physical: 0}
	cursor, err := ftlmetadatareplayorder.RestoreCheckpoint(ftlmetadatarecordslot.Observation{
		State: ftlmappingrecordpage.Committed, Family: ftlmetadatarecordslot.Mapping, Mapping: record,
	})
	if err != nil {
		t.Fatalf("restore sequence %d: %v", sequence, err)
	}
	return cursor
}
