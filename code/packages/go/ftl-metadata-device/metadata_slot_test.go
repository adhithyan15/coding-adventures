package ftlmetadatadevice

import (
	"errors"
	"math"
	"math/rand"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmappingrecord "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatafences "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-fences"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

const metadataRecordPageSize = ftlmappingrecord.FrameSize + 1

func TestObserveMetadataSlotReadsErasedSpentAndCommittedSlots(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	initialDeviceSnapshot := device.Snapshot()
	got, err := ObserveMetadataSlot(device, layout, ledger, profile, 1, 0)
	want := ftlmetadataslotreader.Observation{Block: 1, Page: 0, State: ftlmappingrecordpage.Erased}
	if err != nil || got != want {
		t.Fatalf("erased slot=%+v/%v, want %+v", got, err, want)
	}
	if !sameSnapshot(device.Snapshot(), initialDeviceSnapshot) {
		t.Fatal("erased observation changed the device")
	}

	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 77, Logical: 0, Physical: 2, CompletedErases: 1}
	spentDevice := seedMetadataSlot(t, record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 12})
	spentBefore := spentDevice.Snapshot()
	spent, err := ObserveMetadataSlot(spentDevice, layout, ledger, profile, 1, 0)
	if err != nil || spent.State != ftlmappingrecordpage.Spent || spent.Record != (ftlmappingrecord.Record{}) || spent.CompletedErases != 0 {
		t.Fatalf("spent slot=%+v/%v", spent, err)
	}
	if !sameSnapshot(spentDevice.Snapshot(), spentBefore) {
		t.Fatal("spent observation changed caller state")
	}

	committedDevice := seedMetadataSlot(t, record, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	committedBefore := committedDevice.Snapshot()
	committed, err := ObserveMetadataSlot(committedDevice, layout, ledger, profile, 1, 0)
	want = ftlmetadataslotreader.Observation{Block: 1, Page: 0, State: ftlmappingrecordpage.Committed, Record: record}
	if err != nil || committed != want {
		t.Fatalf("committed slot=%+v/%v, want %+v", committed, err, want)
	}
	if !sameSnapshot(committedDevice.Snapshot(), committedBefore) {
		t.Fatal("committed observation changed caller state")
	}
}

func TestObserveMetadataSlotValidatesCompositionThenFaultGeometryAndAddresses(t *testing.T) {
	device := newMetadataDevice(t, 1, 4, 2)
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	var zeroLayout ftlmetadatalayout.Layout
	var zeroLedger ftlallocationretirement.Ledger
	for _, test := range []struct {
		name        string
		device      ftlnandrelocation.Device
		layout      ftlmetadatalayout.Layout
		ledger      ftlallocationretirement.Ledger
		profile     nandinservicereadfaults.Profile
		block, page int64
		want        error
	}{
		{"layout first", device, zeroLayout, zeroLedger, nandinservicereadfaults.Profile{}, math.MinInt64, math.MinInt64, ftlmetadatalayout.ErrUnconfigured},
		{"ledger next", device, layout, zeroLedger, nandinservicereadfaults.Profile{}, math.MinInt64, math.MinInt64, ftlallocationretirement.ErrUnconfigured},
		{"device geometry before profile", newMetadataDevice(t, 1, 6, 2), layout, ledger, nandinservicereadfaults.Profile{}, math.MinInt64, math.MinInt64, ErrGeometryMismatch},
		{"profile unconfigured", device, layout, ledger, nandinservicereadfaults.Profile{}, math.MinInt64, math.MinInt64, nandinservicereadfaults.ErrUnconfigured},
	} {
		t.Run(test.name, func(t *testing.T) {
			before := test.device.Snapshot()
			got, err := ObserveMetadataSlot(test.device, test.layout, test.ledger, test.profile, test.block, test.page)
			if !errors.Is(err, test.want) || got != (ftlmetadataslotreader.Observation{}) {
				t.Fatalf("observation=%+v err=%v; want zero/%v", got, err, test.want)
			}
			if !sameSnapshot(test.device.Snapshot(), before) {
				t.Fatal("refused observation changed caller device")
			}
		})
	}
	wrongProfile, err := nandinservicereadfaults.New(3, 2)
	if err != nil {
		t.Fatal(err)
	}
	if got, err := ObserveMetadataSlot(device, layout, ledger, wrongProfile, math.MinInt64, 0); !errors.Is(err, ErrFaultProfileGeometryMismatch) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("fault geometry precedes addresses: %+v/%v", got, err)
	}
	for _, test := range []struct {
		block, page int64
		want        error
	}{
		{math.MinInt64, math.MinInt64, nandinservicereadfaults.ErrBlock},
		{math.MaxInt64, math.MinInt64, nandinservicereadfaults.ErrBlock},
		{1, math.MinInt64, nandinservicereadfaults.ErrPage},
		{1, math.MaxInt64, nandinservicereadfaults.ErrPage},
		{0, 0, ErrNotMetadataBlock},
	} {
		got, err := ObserveMetadataSlot(device, layout, ledger, profile, test.block, test.page)
		if !errors.Is(err, test.want) || got != (ftlmetadataslotreader.Observation{}) {
			t.Fatalf("address/selection (%d,%d)=%+v/%v, want zero/%v", test.block, test.page, got, err, test.want)
		}
	}
}

func TestObserveMetadataSlotReturnsFirstReservedBlockWithOwner(t *testing.T) {
	device := newMetadataDevice(t, 6, 8, 2)
	for logical := int64(0); logical < 6; logical++ {
		var err error
		device, _, err = device.Write(logical, erasedMetadataPayload(), ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
	}
	layout, ledger, profile := newMetadataStack(t, 4, 8, 2, []int64{1, 2})
	got, err := ObserveMetadataSlot(device, layout, ledger, profile, 2, 0)
	var failure MetadataBlockHasOwners
	if !errors.As(err, &failure) || !errors.Is(err, ErrMetadataBlockHasOwners) || failure.Block != 1 || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("first reservation owner result=%+v/%v, want block 1 owner refusal", got, err)
	}
	if want := ErrMetadataBlockHasOwners.Error() + ": block 1"; err.Error() != want {
		t.Fatalf("owner refusal text=%q, want %q", err.Error(), want)
	}

	// A same-geometry alternate layout may reserve a block that the ordinary
	// metadata layout left with a live data owner.
	alternate, err := ftlmetadatalayout.New(4, 2, []int64{0})
	if err != nil {
		t.Fatal(err)
	}
	ledger, err = ftlallocationretirement.New(8, 2, nil)
	if err != nil {
		t.Fatal(err)
	}
	got, err = ObserveMetadataSlot(device, alternate, ledger, profile, 0, 0)
	if !errors.As(err, &failure) || failure.Block != 0 || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("alternate same-size owner result=%+v/%v", got, err)
	}
}

func TestObserveMetadataSlotFaultAndOwnerPrecedence(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	unavailable, err := profile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	device := newMetadataDevice(t, 1, 4, 2)
	if got, err := ObserveMetadataSlot(device, layout, ledger, unavailable, 1, 0); !errors.Is(err, nandinservicereadfaults.ErrBlockUnavailable) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("unavailable empty slot=%+v/%v", got, err)
	}
	owned := newMetadataDevice(t, 3, 8, 2)
	for logical := int64(0); logical < 3; logical++ {
		owned, _, err = owned.Write(logical, erasedMetadataPayload(), ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
	}
	wideLayout, wideLedger, wideProfile := newMetadataStack(t, 4, 8, 2, []int64{1})
	unavailable, err = wideProfile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	got, err := ObserveMetadataSlot(owned, wideLayout, wideLedger, unavailable, 1, 0)
	var failure MetadataBlockHasOwners
	if !errors.As(err, &failure) || failure.Block != 1 || errors.Is(err, nandinservicereadfaults.ErrBlockUnavailable) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("owner mismatch must precede selected block fault: %+v/%v", got, err)
	}
}

func TestObserveMetadataSlotRetainsIncompleteAndCompletedGeneration(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 4, 8, 2, []int64{1})
	record := ftlmappingrecord.Record{Kind: ftlmappingrecord.Publish, Sequence: 9, Logical: 0, Physical: 2}
	device := newMetadataDevice(t, 1, 8, 2)
	var err error
	for index := 0; index < 5; index++ {
		cut := ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete}
		payload := erasedMetadataPayload()
		if index == 4 {
			payload = metadataRecordPayload(t, record)
		}
		device, _, err = device.Write(0, payload, cut)
		if err != nil {
			t.Fatal(err)
		}
	}
	owner, present, err := device.ObserveOwner(0)
	if err != nil || !present || owner.Owner.Physical != 4 {
		t.Fatalf("setup owner=%+v present=%v err=%v", owner, present, err)
	}
	device, err = device.InvalidateOwner(owner)
	if err != nil {
		t.Fatal(err)
	}
	partial, _, err := device.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterPrefix, PrefixPages: 1})
	if err != nil {
		t.Fatal(err)
	}
	if got, err := ObserveMetadataSlot(partial, layout, ledger, profile, 1, 0); !errors.Is(err, ftlmetadataslotreader.ErrIncompleteErase) || got != (ftlmetadataslotreader.Observation{}) {
		t.Fatalf("incomplete metadata block=%+v/%v", got, err)
	}
	released, receipt, err := partial.EraseBlock(1, ftlnandrelocation.EraseCut{Kind: nandblockerasecuts.AfterMedia})
	if err != nil || !receipt.Released || receipt.Acknowledged {
		t.Fatalf("lost-ack metadata erase receipt=%+v err=%v", receipt, err)
	}
	got, err := ObserveMetadataSlot(released, layout, ledger, profile, 1, 0)
	want := ftlmetadataslotreader.Observation{Block: 1, Page: 0, CompletedErases: 1, State: ftlmappingrecordpage.Erased}
	if err != nil || got != want {
		t.Fatalf("post-erase metadata observation=%+v/%v, want %+v", got, err, want)
	}
}

func TestObserveMetadataSlotMatchesDirectLowerAdmissionAcrossSeeds(t *testing.T) {
	random := rand.New(rand.NewSource(0xDB05E2B2C2))
	for sample := 0; sample < 512; sample++ {
		device := newMetadataDevice(t, 2, 8, 2)
		layout, ledger, profile := newMetadataStack(t, 4, 8, 2, []int64{1 + int64(random.Intn(3))})
		for step := 0; step < 8; step++ {
			switch random.Intn(3) {
			case 0:
				logical := int64(random.Intn(2))
				device, _, _ = device.Write(logical, randomMetadataPayload(random), ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
			case 1:
				if random.Intn(4) == 0 {
					profile, _ = profile.MarkUnavailable(random.Intn(4))
				}
			}
		}
		block := int64(1 + random.Intn(3))
		page := int64(random.Intn(2))
		got, gotErr := ObserveMetadataSlot(device, layout, ledger, profile, block, page)
		want, wantErr := lowerObservationModel(device, layout, ledger, profile, block, page)
		if !sameErrorClass(gotErr, wantErr) || got != want {
			t.Fatalf("seed sample %d (%d,%d) got=%+v/%v, want=%+v/%v", sample, block, page, got, gotErr, want, wantErr)
		}
	}
}

func FuzzObserveMetadataSlotHistory(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3, 1, 0, 2, 1})
	f.Add([]byte{3, 0, 1, 2, 0, 3, 1, 2})
	f.Add([]byte{2, 3, 0, 1, 2, 1, 3, 0})
	f.Fuzz(func(t *testing.T, commands []byte) {
		if len(commands) > 128 {
			t.Skip()
		}
		device := newMetadataDevice(t, 2, 8, 2)
		layout, ledger, profile := newMetadataStack(t, 4, 8, 2, []int64{1})
		for index, command := range commands {
			switch command % 3 {
			case 0:
				logical := int64((command >> 2) % 2)
				payload := erasedMetadataPayload()
				copy(payload, []byte{command, byte(index), 0xff, 0})
				device, _, _ = device.Write(logical, payload, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
			case 1:
				if command&0x80 != 0 {
					profile, _ = profile.MarkUnavailable(int(command>>2) % 4)
				}
			}
			block := int64(1 + command%3)
			page := int64((command >> 4) % 2)
			got, gotErr := ObserveMetadataSlot(device, layout, ledger, profile, block, page)
			want, wantErr := lowerObservationModel(device, layout, ledger, profile, block, page)
			if !sameErrorClass(gotErr, wantErr) || got != want {
				t.Fatalf("history %d observation=%+v/%v want=%+v/%v", index, got, gotErr, want, wantErr)
			}
		}
	})
}

func lowerObservationModel(device ftlnandrelocation.Device, layout ftlmetadatalayout.Layout, ledger ftlallocationretirement.Ledger, profile nandinservicereadfaults.Profile, block, page int64) (ftlmetadataslotreader.Observation, error) {
	fences, err := ftlmetadatafences.ObserveFences(layout, ledger)
	if err != nil {
		return ftlmetadataslotreader.Observation{}, err
	}
	profileBlocks, profileWidth := profile.Geometry()
	if profileBlocks == 0 || profileWidth == 0 {
		return ftlmetadataslotreader.Observation{}, nandinservicereadfaults.ErrUnconfigured
	}
	if int64(profileWidth) != fences.PagesPerBlock || profileBlocks != len(fences.Metadata) {
		return ftlmetadataslotreader.Observation{}, ErrFaultProfileGeometryMismatch
	}
	if block < 0 || block >= int64(profileBlocks) {
		return ftlmetadataslotreader.Observation{}, nandinservicereadfaults.ErrBlock
	}
	if page < 0 || page >= int64(profileWidth) {
		return ftlmetadataslotreader.Observation{}, nandinservicereadfaults.ErrPage
	}
	if !fences.Metadata[int(block)] {
		return ftlmetadataslotreader.Observation{}, ErrNotMetadataBlock
	}
	snapshot := device.Snapshot()
	for reservedBlock, reserved := range fences.Metadata {
		if !reserved {
			continue
		}
		first := int64(reservedBlock) * fences.PagesPerBlock
		end := first + fences.PagesPerBlock
		for _, physical := range snapshot.Map.LogicalToPhysical {
			if physical >= first && physical < end && snapshot.Map.PhysicalStatus[int(physical)] == ftlpagemap.Live {
				return ftlmetadataslotreader.Observation{}, MetadataBlockHasOwners{Block: int64(reservedBlock)}
			}
		}
	}
	raw, err := device.ObserveBlock(block)
	if err != nil {
		return ftlmetadataslotreader.Observation{}, err
	}
	return ftlmetadataslotreader.ObserveSlot(raw, profile, block, page)
}

func sameErrorClass(left, right error) bool {
	if left == nil || right == nil {
		return left == right
	}
	return errors.Is(left, right) || errors.Is(right, left)
}

func newMetadataStack(t *testing.T, blocks, physical, width int64, metadata []int64) (ftlmetadatalayout.Layout, ftlallocationretirement.Ledger, nandinservicereadfaults.Profile) {
	t.Helper()
	layout, err := ftlmetadatalayout.New(blocks, width, metadata)
	if err != nil {
		t.Fatal(err)
	}
	ledger, err := ftlallocationretirement.New(physical, width, nil)
	if err != nil {
		t.Fatal(err)
	}
	profile, err := nandinservicereadfaults.New(int(blocks), int(width))
	if err != nil {
		t.Fatal(err)
	}
	return layout, ledger, profile
}

func newMetadataDevice(t *testing.T, logical, physical, width int64) ftlnandrelocation.Device {
	t.Helper()
	device, err := ftlnandrelocation.NewWithEraseBlocks(logical, physical, metadataRecordPageSize, width, 4)
	if err != nil {
		t.Fatal(err)
	}
	return device
}

func erasedMetadataPayload() []byte {
	payload := make([]byte, metadataRecordPageSize)
	for index := range payload {
		payload[index] = 0xff
	}
	return payload
}

func metadataRecordPayload(t *testing.T, record ftlmappingrecord.Record) []byte {
	t.Helper()
	frame, err := ftlmappingrecord.Encode(record)
	if err != nil {
		t.Fatal(err)
	}
	payload := append([]byte(nil), frame[:]...)
	return append(payload, 0)
}

func seedMetadataSlot(t *testing.T, record ftlmappingrecord.Record, cut nandpageprogramcuts.Cut) ftlnandrelocation.Device {
	t.Helper()
	device := newMetadataDevice(t, 1, 4, 2)
	for index := 0; index < 2; index++ {
		var err error
		device, _, err = device.Write(0, erasedMetadataPayload(), ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
	}
	device, _, err := device.Write(0, metadataRecordPayload(t, record), ftlnandrelocation.Cut(cut))
	if err != nil {
		t.Fatal(err)
	}
	if cut.Kind == nandpageprogramcuts.Complete {
		observation, present, err := device.ObserveOwner(0)
		if err != nil || !present || observation.Owner.Physical != 2 {
			t.Fatalf("seeded slot owner=%+v present=%v err=%v", observation, present, err)
		}
		device, err = device.InvalidateOwner(observation)
		if err != nil {
			t.Fatal(err)
		}
	}
	return device
}

func randomMetadataPayload(random *rand.Rand) []byte {
	payload := make([]byte, metadataRecordPageSize)
	for index := range payload {
		payload[index] = byte(random.Intn(256))
	}
	return payload
}
