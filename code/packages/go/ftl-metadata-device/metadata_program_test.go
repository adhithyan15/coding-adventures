package ftlmetadatadevice

import (
	"errors"
	"math"
	"math/rand"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestProgramMetadataSlotEveryPrefixAndCutMatchesByteModel(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	records := []ftlmappingrecord.Record{
		{Kind: ftlmappingrecord.Publish, Sequence: 12, Logical: 17, Physical: 0, CompletedErases: 3},
		{Kind: ftlmappingrecord.Lose, Sequence: 13, Logical: 17, Physical: 1, CompletedErases: 3, PriorPublication: 12},
	}
	cuts := []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}}
	for prefix := 0; prefix <= ftlmappingrecord.FrameSize; prefix++ {
		cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
	}
	cuts = append(cuts,
		nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia},
		nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete},
	)
	checks := 0
	for _, record := range records {
		payload, err := ftlmappingrecordpage.EncodeSlot(record)
		if err != nil {
			t.Fatal(err)
		}
		for _, cut := range cuts {
			device := newMetadataDevice(t, 1, 4, 2)
			before := device.Snapshot()
			wantSnapshot, wantReceipt, wantState := modelMetadataProgram(before, 2, payload[:], cut)
			got, receipt, err := ProgramMetadataSlot(device, layout, ledger, profile, 1, 0, record, ftlnandrelocation.Cut(cut))
			if err != nil || receipt != wantReceipt || !sameSnapshot(got.Snapshot(), wantSnapshot) {
				t.Fatalf("record %d cut %+v receipt=%+v err=%v want=%+v", record.Sequence, cut, receipt, err, wantReceipt)
			}
			if !sameSnapshot(device.Snapshot(), before) {
				t.Fatalf("record %d cut %+v mutated predecessor", record.Sequence, cut)
			}
			observation, err := ObserveMetadataSlot(got, layout, ledger, profile, 1, 0)
			if err != nil || observation.Block != 1 || observation.Page != 0 || observation.CompletedErases != 0 || observation.State != wantState {
				t.Fatalf("record %d cut %+v observation=%+v/%v want state %v", record.Sequence, cut, observation, err, wantState)
			}
			if wantState == ftlmappingrecordpage.Committed && observation.Record != record {
				t.Fatalf("committed record=%+v want %+v", observation.Record, record)
			}
			if wantState != ftlmappingrecordpage.Committed && observation.Record != (ftlmappingrecord.Record{}) {
				t.Fatalf("uncommitted slot exposed record %+v at cut %+v", observation.Record, cut)
			}
			if cut.Kind == nandpageprogramcuts.AfterPrefix && cut.PrefixBytes == ftlmappingrecord.FrameSize {
				if !receipt.Programmed || receipt.Acknowledged || observation.State != ftlmappingrecordpage.Spent {
					t.Fatalf("full-frame prefix not spent: receipt=%+v observation=%+v", receipt, observation)
				}
				frame, decodeErr := ftlmappingrecord.Decode(wantSnapshot.Pages[2].Bytes[:ftlmappingrecord.FrameSize])
				if decodeErr != nil || frame != record || wantSnapshot.Pages[2].Bytes[ftlmappingrecord.FrameSize] != 0xff {
					t.Fatalf("full-frame prefix does not hold exact frame with erased marker: %+v/%v", frame, decodeErr)
				}
			}
			checks++
		}
	}
	if checks != 112 {
		t.Fatalf("program transitions=%d, want 112", checks)
	}
}

func TestProgramMetadataSlotGuardAndErrorPrecedence(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	invalid := ftlmappingrecord.Record{Kind: 99}
	valid := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 1}
	wrongDevice := newMetadataDevice(t, 1, 6, 2)
	wrongProfile, err := nandinservicereadfaults.New(3, 2)
	if err != nil {
		t.Fatal(err)
	}
	unavailable, err := profile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	var zeroLayout ftlmetadatalayout.Layout
	var zeroLedger ftlallocationretirement.Ledger
	cases := []struct {
		name    string
		device  ftlnandrelocation.Device
		layout  ftlmetadatalayout.Layout
		ledger  ftlallocationretirement.Ledger
		profile nandinservicereadfaults.Profile
		block   int64
		page    int64
		record  ftlmappingrecord.Record
		cut     nandpageprogramcuts.Cut
		want    error
	}{
		{"layout first", device, zeroLayout, zeroLedger, profile, math.MinInt64, math.MinInt64, invalid, nandpageprogramcuts.Cut{Kind: 255}, ftlmetadatalayout.ErrUnconfigured},
		{"ledger next", device, layout, zeroLedger, profile, math.MinInt64, math.MinInt64, invalid, nandpageprogramcuts.Cut{Kind: 255}, ftlallocationretirement.ErrUnconfigured},
		{"device geometry", wrongDevice, layout, ledger, profile, math.MinInt64, math.MinInt64, invalid, nandpageprogramcuts.Cut{Kind: 255}, ErrGeometryMismatch},
		{"profile unconfigured", device, layout, ledger, nandinservicereadfaults.Profile{}, math.MinInt64, math.MinInt64, invalid, nandpageprogramcuts.Cut{Kind: 255}, nandinservicereadfaults.ErrUnconfigured},
		{"profile geometry", device, layout, ledger, wrongProfile, math.MinInt64, math.MinInt64, invalid, nandpageprogramcuts.Cut{Kind: 255}, ErrFaultProfileGeometryMismatch},
		{"signed block", device, layout, ledger, profile, math.MinInt64, 0, invalid, nandpageprogramcuts.Cut{Kind: 255}, nandinservicereadfaults.ErrBlock},
		{"signed page", device, layout, ledger, profile, 1, math.MaxInt64, invalid, nandpageprogramcuts.Cut{Kind: 255}, nandinservicereadfaults.ErrPage},
		{"not reserved", device, layout, ledger, profile, 0, 0, invalid, nandpageprogramcuts.Cut{Kind: 255}, ErrNotMetadataBlock},
		{"unreadable before invalid record", device, layout, ledger, unavailable, 1, 0, invalid, nandpageprogramcuts.Cut{Kind: 255}, nandinservicereadfaults.ErrBlockUnavailable},
		{"record before cut", device, layout, ledger, profile, 1, 0, invalid, nandpageprogramcuts.Cut{Kind: 255}, ftlmappingrecord.ErrKind},
		{"cut after valid record", device, layout, ledger, profile, 1, 0, valid, nandpageprogramcuts.Cut{Kind: 255}, nandpageprogramcuts.ErrInvalidCut},
		{"negative prefix", device, layout, ledger, profile, 1, 0, valid, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: -1}, nandpageprogramcuts.ErrInvalidCut},
		{"oversized prefix", device, layout, ledger, profile, 1, 0, valid, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: metadataRecordPageSize}, nandpageprogramcuts.ErrInvalidCut},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			before := test.device.Snapshot()
			next, receipt, gotErr := ProgramMetadataSlot(test.device, test.layout, test.ledger, test.profile, test.block, test.page, test.record, ftlnandrelocation.Cut(test.cut))
			if gotErr != test.want || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(next.Snapshot(), before) {
				t.Fatalf("next and receipt must be unchanged/zero: receipt=%+v err=%v want %v", receipt, gotErr, test.want)
			}
		})
	}

	// The reserved-owner scan is earlier than readability and record encoding.
	owned := newMetadataDevice(t, 5, 6, 2)
	for logical := int64(0); logical < 5; logical++ {
		owned, _, err = owned.Write(logical, erasedMetadataPayload(), ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
	}
	wideLayout, wideLedger, wideProfile := newMetadataStack(t, 3, 6, 2, []int64{1, 2})
	wideProfile, err = wideProfile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	before := owned.Snapshot()
	next, receipt, gotErr := ProgramMetadataSlot(owned, wideLayout, wideLedger, wideProfile, 2, 0, invalid, ftlnandrelocation.Cut{Kind: 255})
	var ownerFailure MetadataBlockHasOwners
	if !errors.As(gotErr, &ownerFailure) || ownerFailure.Block != 1 || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(next.Snapshot(), before) {
		t.Fatalf("first reserved owner should precede selected read fault: receipt=%+v err=%v", receipt, gotErr)
	}
}

func TestProgramMetadataSlotRetryAndConsumedSlotRefusal(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	base := newMetadataDevice(t, 1, 4, 2)
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 5, Logical: 0, Physical: 0}
	before := base.Snapshot()
	unchanged, receipt, err := ProgramMetadataSlot(base, layout, ledger, profile, 1, 0, record, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.BeforeAccept})
	if err != nil || receipt != (ftlnandrelocation.UnownedProgramReceipt{Physical: 2}) || !sameSnapshot(unchanged.Snapshot(), before) {
		t.Fatalf("before-accept receipt=%+v err=%v", receipt, err)
	}
	complete, completeReceipt, err := ProgramMetadataSlot(unchanged, layout, ledger, profile, 1, 0, record, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil || completeReceipt != (ftlnandrelocation.UnownedProgramReceipt{Physical: 2, Programmed: true, Acknowledged: true}) {
		t.Fatalf("retry receipt=%+v err=%v", completeReceipt, err)
	}
	completeBefore := complete.Snapshot()
	_, retryReceipt, retryErr := ProgramMetadataSlot(complete, layout, ledger, profile, 1, 0, record, ftlnandrelocation.Cut{Kind: 255})
	if retryErr != ftlpagemap.ErrPhysicalPageUnavailable || retryReceipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(complete.Snapshot(), completeBefore) {
		t.Fatalf("repeated physical program receipt=%+v err=%v", retryReceipt, retryErr)
	}
}

func TestProgramMetadataSlotPreservesDataOwnerAndEraseGeneration(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	var err error
	device, _, err = device.Write(0, erasedMetadataPayload(), ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	device, _, err = device.ProgramUnownedPage(1, 0, erasedMetadataPayload(), ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil {
		t.Fatal(err)
	}
	device, receipt, err := device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.Complete})
	if err != nil || !receipt.Released || !receipt.Acknowledged {
		t.Fatalf("generation setup erase=%+v err=%v", receipt, err)
	}
	ownerBefore, present, err := device.ObserveOwner(0)
	if err != nil || !present {
		t.Fatalf("data owner setup=%+v/%t/%v", ownerBefore, present, err)
	}
	blocksBefore := device.ReclamationSnapshot()
	deviceBefore := device.Snapshot()
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 88, Logical: 0, Physical: 0, CompletedErases: 1}
	next, programReceipt, err := ProgramMetadataSlot(device, layout, ledger, profile, 1, 1, record, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.AfterMedia})
	if err != nil || programReceipt != (ftlnandrelocation.UnownedProgramReceipt{Physical: 3, Programmed: true}) {
		t.Fatalf("metadata program receipt=%+v err=%v", programReceipt, err)
	}
	ownerAfter, stillPresent, err := next.ObserveOwner(0)
	if err != nil || !stillPresent || ownerAfter != ownerBefore {
		t.Fatalf("metadata write changed data owner: before=%+v after=%+v present=%t err=%v", ownerBefore, ownerAfter, stillPresent, err)
	}
	deviceAfter := next.Snapshot()
	if !equalPages(copyPageRange(deviceAfter.Pages, 0, 2), copyPageRange(deviceBefore.Pages, 0, 2)) ||
		!equalStatuses(deviceAfter.Map.PhysicalStatus[:2], deviceBefore.Map.PhysicalStatus[:2]) {
		t.Fatal("metadata write changed data-page bytes or status")
	}
	blocksAfter := next.ReclamationSnapshot()
	if blocksAfter.PagesPerBlock != blocksBefore.PagesPerBlock || blocksAfter.MaxCompletedErases != blocksBefore.MaxCompletedErases || len(blocksAfter.Blocks) != len(blocksBefore.Blocks) {
		t.Fatalf("metadata write changed block geometry: before=%+v after=%+v", blocksBefore, blocksAfter)
	}
	for index := range blocksBefore.Blocks {
		if blocksAfter.Blocks[index] != blocksBefore.Blocks[index] {
			t.Fatalf("metadata write changed erase generation %d: %v -> %v", index, blocksBefore.Blocks[index], blocksAfter.Blocks[index])
		}
	}
	if deviceBefore.Map.LogicalToPhysical[0] != 0 || deviceAfter.Map.LogicalToPhysical[0] != 0 {
		t.Fatalf("data owner mapping changed across metadata write: before=%v after=%v", deviceBefore.Map.LogicalToPhysical, deviceAfter.Map.LogicalToPhysical)
	}
}

func TestProgramMetadataSlotRefusesIncompleteEraseBeforeCut(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 7}
	device, _, err := ProgramMetadataSlot(device, layout, ledger, profile, 1, 0, record, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	partial, _, err := device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil || !partial.ReclamationSnapshot().Blocks[1].IncompleteErase {
		t.Fatalf("incomplete erase setup: err=%v blocks=%+v", err, partial.ReclamationSnapshot().Blocks)
	}
	before := partial.Snapshot()
	_, receipt, gotErr := ProgramMetadataSlot(partial, layout, ledger, profile, 1, 1, record, ftlnandrelocation.Cut{Kind: 255})
	if gotErr != ftlnandrelocation.ErrEvacuationBlockIncomplete || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(partial.Snapshot(), before) {
		t.Fatalf("incomplete erase must precede cut: receipt=%+v err=%v", receipt, gotErr)
	}
}

func TestProgramMetadataSlotUnreadableBeforeEncoding(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	profile, err := profile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	device := newMetadataDevice(t, 1, 4, 2)
	before := device.Snapshot()
	_, receipt, gotErr := ProgramMetadataSlot(device, layout, ledger, profile, 1, 0, ftlmappingrecord.Record{Kind: 99}, ftlnandrelocation.Cut{Kind: 255})
	if gotErr != nandinservicereadfaults.ErrBlockUnavailable || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(device.Snapshot(), before) {
		t.Fatalf("unreadable page must refuse before encoding: receipt=%+v err=%v", receipt, gotErr)
	}
}

func TestProgramMetadataSlotCompositionGuardPrecedesEncoding(t *testing.T) {
	_, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	var unconfigured ftlmetadatalayout.Layout
	before := device.Snapshot()
	_, receipt, gotErr := ProgramMetadataSlot(device, unconfigured, ledger, profile, 1, 0, ftlmappingrecord.Record{Kind: 99}, ftlnandrelocation.Cut{Kind: 255})
	if gotErr != ftlmetadatalayout.ErrUnconfigured || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(device.Snapshot(), before) {
		t.Fatalf("composition guard must precede encoding: receipt=%+v err=%v", receipt, gotErr)
	}
}

func TestProgramMetadataSlotForwardsExactCutAndPayload(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 67, Logical: 9, Physical: 0, CompletedErases: 2}
	wantPayload := metadataRecordPayload(t, record)
	cut := nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 1}
	next, receipt, err := ProgramMetadataSlot(device, layout, ledger, profile, 1, 0, record, ftlnandrelocation.Cut(cut))
	if err != nil || receipt != (ftlnandrelocation.UnownedProgramReceipt{Physical: 2, Programmed: true}) {
		t.Fatalf("exact cut receipt=%+v err=%v", receipt, err)
	}
	snapshot := next.Snapshot()
	for index, page := range snapshot.Pages {
		if index == 2 {
			if page.Bytes[0] != wantPayload[0] || page.Programmed != true {
				t.Fatalf("selected page byte/state=%02x/%t want %02x/true", page.Bytes[0], page.Programmed, wantPayload[0])
			}
			for offset := 1; offset < len(page.Bytes); offset++ {
				if page.Bytes[offset] != 0xff {
					t.Fatalf("prefix changed byte %d to %02x", offset, page.Bytes[offset])
				}
			}
			continue
		}
		for offset, value := range page.Bytes {
			if value != 0xff || page.Programmed {
				t.Fatalf("nonselected physical page %d changed at byte %d", index, offset)
			}
		}
	}
	observation, err := ObserveMetadataSlot(next, layout, ledger, profile, 1, 0)
	if err != nil || observation.State != ftlmappingrecordpage.Spent || observation.Record != (ftlmappingrecord.Record{}) {
		t.Fatalf("one-byte prefix must remain uncommitted: %+v/%v", observation, err)
	}
}

func TestSeededProgramMetadataSlotHistories(t *testing.T) {
	random := rand.New(rand.NewSource(0xDB05E2B3))
	layout, ledger, baseProfile := newMetadataStack(t, 2, 4, 2, []int64{1})
	records := []ftlmappingrecord.Record{
		{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 9, Physical: 0},
		{Kind: ftlmappingrecord.Lose, Sequence: 2, Logical: 9, Physical: 1, PriorPublication: 1},
		{Kind: 99, Sequence: 1},
	}
	cuts := []nandpageprogramcuts.Cut{
		{Kind: nandpageprogramcuts.BeforeAccept},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 0},
		{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 52},
		{Kind: nandpageprogramcuts.AfterMedia},
		{Kind: nandpageprogramcuts.Complete},
		{Kind: 255},
	}
	commands, accepted, refused := 0, 0, 0
	for history := 0; history < 128; history++ {
		device := newMetadataDevice(t, 1, 4, 2)
		profile := baseProfile
		for step := 0; step < 16; step++ {
			command := byte(random.Intn(256))
			if command&0x80 != 0 {
				profile, _ = profile.MarkUnavailable(1)
			}
			record := records[int(command>>3)%len(records)]
			cut := cuts[int(command>>1)%len(cuts)]
			before := device.Snapshot()
			wantDevice, wantReceipt, wantErr := referenceMetadataProgram(device, layout, ledger, profile, 1, 0, record, cut)
			gotDevice, gotReceipt, gotErr := ProgramMetadataSlot(device, layout, ledger, profile, 1, 0, record, ftlnandrelocation.Cut(cut))
			if gotErr != wantErr || gotReceipt != wantReceipt || !sameSnapshot(gotDevice.Snapshot(), wantDevice.Snapshot()) {
				t.Fatalf("history %d step %d got receipt=%+v err=%v, want %+v/%v", history, step, gotReceipt, gotErr, wantReceipt, wantErr)
			}
			if !sameSnapshot(device.Snapshot(), before) {
				t.Fatalf("history %d step %d mutated predecessor", history, step)
			}
			if gotErr == nil {
				accepted++
			} else {
				refused++
			}
			device = gotDevice
			commands++
		}
	}
	if commands != 2048 || accepted == 0 || refused == 0 {
		t.Fatalf("unexpected seeded counts commands=%d accepted=%d refused=%d", commands, accepted, refused)
	}
	t.Logf("seed 0xDB05E2B3: %d commands, %d accepted, %d refused", commands, accepted, refused)
}

func FuzzProgramMetadataSlot(f *testing.F) {
	for _, commands := range [][]byte{{0, 2, 4, 6, 8}, {7, 15, 31, 63, 127}, {128, 129, 130, 131, 132}} {
		f.Add(commands)
	}
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 128 {
			t.Skip()
		}
		layout, ledger, baseProfile := newMetadataStack(t, 2, 4, 2, []int64{1})
		device := newMetadataDevice(t, 1, 4, 2)
		profile := baseProfile
		records := []ftlmappingrecord.Record{
			{Kind: ftlmappingrecord.Publish, Sequence: 1, Logical: 9, Physical: 0},
			{Kind: ftlmappingrecord.Lose, Sequence: 2, Logical: 9, Physical: 1, PriorPublication: 1},
			{Kind: 99, Sequence: 1},
		}
		for index, command := range commands {
			if command&0x80 != 0 {
				profile, _ = profile.MarkUnavailable(1)
			}
			record := records[int(command>>3)%len(records)]
			var cut nandpageprogramcuts.Cut
			switch command % 4 {
			case 0:
				cut = nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.BeforeAccept}
			case 1:
				cut = nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: int(command>>2) % 53}
			case 2:
				cut = nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}
			default:
				cut = nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete}
			}
			page := int64((command >> 5) % 2)
			wantDevice, wantReceipt, wantErr := referenceMetadataProgram(device, layout, ledger, profile, 1, page, record, cut)
			gotDevice, gotReceipt, gotErr := ProgramMetadataSlot(device, layout, ledger, profile, 1, page, record, ftlnandrelocation.Cut(cut))
			if gotErr != wantErr || gotReceipt != wantReceipt || !sameSnapshot(gotDevice.Snapshot(), wantDevice.Snapshot()) {
				t.Fatalf("command %d got receipt=%+v err=%v, want %+v/%v", index, gotReceipt, gotErr, wantReceipt, wantErr)
			}
			device = gotDevice
		}
	})
}

func referenceMetadataProgram(
	device ftlnandrelocation.Device,
	layout ftlmetadatalayout.Layout,
	ledger ftlallocationretirement.Ledger,
	profile nandinservicereadfaults.Profile,
	block, page int64,
	record ftlmappingrecord.Record,
	cut nandpageprogramcuts.Cut,
) (ftlnandrelocation.Device, ftlnandrelocation.UnownedProgramReceipt, error) {
	if _, err := observeDeviceFences(device, layout, ledger); err != nil {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, err
	}
	blocks, width := profile.Geometry()
	if blocks == 0 || width == 0 {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, nandinservicereadfaults.ErrUnconfigured
	}
	if width != 2 || blocks != 2 {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, ErrFaultProfileGeometryMismatch
	}
	if block < 0 || block >= int64(blocks) {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, nandinservicereadfaults.ErrBlock
	}
	if page < 0 || page >= int64(width) {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, nandinservicereadfaults.ErrPage
	}
	if block != 1 {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, ErrNotMetadataBlock
	}
	for reserved := int64(1); reserved <= block; reserved++ {
		live, err := device.LivePagesInBlock(reserved)
		if err != nil {
			return device, ftlnandrelocation.UnownedProgramReceipt{}, err
		}
		if live != 0 {
			return device, ftlnandrelocation.UnownedProgramReceipt{}, MetadataBlockHasOwners{Block: reserved}
		}
	}
	if err := profile.CheckRead(int(block), int(page)); err != nil {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, err
	}
	payload, err := ftlmappingrecordpage.EncodeSlot(record)
	if err != nil {
		return device, ftlnandrelocation.UnownedProgramReceipt{}, err
	}
	return device.ProgramUnownedPage(block, page, payload[:], ftlnandrelocation.Cut(cut))
}

func modelMetadataProgram(
	before ftlnandrelocation.Snapshot,
	physical int,
	payload []byte,
	cut nandpageprogramcuts.Cut,
) (ftlnandrelocation.Snapshot, ftlnandrelocation.UnownedProgramReceipt, ftlmappingrecordpage.SlotState) {
	want := cloneSnapshot(before)
	receipt := ftlnandrelocation.UnownedProgramReceipt{Physical: int64(physical)}
	state := ftlmappingrecordpage.Erased
	switch cut.Kind {
	case nandpageprogramcuts.BeforeAccept:
	case nandpageprogramcuts.AfterPrefix:
		copy(want.Pages[physical].Bytes, payload[:cut.PrefixBytes])
		want.Pages[physical].Programmed = true
		want.Map.PhysicalStatus[physical] = ftlpagemap.Stale
		receipt.Programmed = true
		state = ftlmappingrecordpage.Spent
	case nandpageprogramcuts.AfterMedia:
		copy(want.Pages[physical].Bytes, payload)
		want.Pages[physical].Programmed = true
		want.Map.PhysicalStatus[physical] = ftlpagemap.Stale
		receipt.Programmed = true
		state = ftlmappingrecordpage.Committed
	case nandpageprogramcuts.Complete:
		copy(want.Pages[physical].Bytes, payload)
		want.Pages[physical].Programmed = true
		want.Map.PhysicalStatus[physical] = ftlpagemap.Stale
		receipt.Programmed = true
		receipt.Acknowledged = true
		state = ftlmappingrecordpage.Committed
	}
	return want, receipt, state
}

func cloneSnapshot(snapshot ftlnandrelocation.Snapshot) ftlnandrelocation.Snapshot {
	clone := ftlnandrelocation.Snapshot{
		Map: ftlpagemap.Snapshot{
			LogicalToPhysical: append([]int64(nil), snapshot.Map.LogicalToPhysical...),
			PhysicalStatus:    append([]ftlpagemap.PhysicalStatus(nil), snapshot.Map.PhysicalStatus...),
		},
		Pages: make([]nandpageprogramcuts.PageState, len(snapshot.Pages)),
	}
	for index, page := range snapshot.Pages {
		clone.Pages[index] = nandpageprogramcuts.PageState{Bytes: append([]byte(nil), page.Bytes...), Programmed: page.Programmed}
	}
	return clone
}
