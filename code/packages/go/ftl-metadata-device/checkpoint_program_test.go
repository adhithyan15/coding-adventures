package ftlmetadatadevice

import (
	"errors"
	"reflect"
	"testing"

	ftlallocationretirement "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-allocation-retirement"
	ftlmappingrecordpage "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-mapping-record-page"
	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	ftlnandrelocation "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-nand-relocation"
	ftlpagemap "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-page-map"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func committedCheckpointPayload() [53]byte {
	var payload [53]byte
	for index := 0; index < 52; index++ {
		payload[index] = byte(index*37 + 11)
	}
	payload[52] = 0
	return payload
}

func TestProgramCheckpointSlotEveryCutMatchesIndependentByteModel(t *testing.T) {
	payload := committedCheckpointPayload()
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	cuts := []nandpageprogramcuts.Cut{{Kind: nandpageprogramcuts.BeforeAccept}}
	for prefix := 0; prefix < len(payload); prefix++ {
		cuts = append(cuts, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: prefix})
	}
	cuts = append(cuts,
		nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia},
		nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete},
	)
	for _, cut := range cuts {
		device := newMetadataDevice(t, 1, 4, 2)
		before := device.Snapshot()
		wantSnapshot, wantReceipt, wantState := modelCheckpointProgram(before, 2, payload, cut)
		got, receipt, err := ProgramCheckpointSlot(device, layout, ledger, profile, 1, 0, payload, ftlnandrelocation.Cut(cut))
		if err != nil || receipt != wantReceipt || !sameSnapshot(got.Snapshot(), wantSnapshot) {
			t.Fatalf("cut=%+v receipt=%+v err=%v want=%+v", cut, receipt, err, wantReceipt)
		}
		if !sameSnapshot(device.Snapshot(), before) {
			t.Fatalf("cut=%+v mutated predecessor", cut)
		}
		block, err := got.ObserveBlock(1)
		if err != nil {
			t.Fatal(err)
		}
		raw, err := ftlmetadataslotreader.ObserveRawSlot(block, profile, 1, 0)
		_, state, inspectErr := ftlmappingrecordpage.InspectEnvelope(nandpageprogramcuts.PageState{Bytes: raw.Bytes[:], Programmed: raw.Programmed})
		if err != nil || inspectErr != nil || state != wantState {
			t.Fatalf("cut=%+v raw slot=%#v state=%d errors=%v/%v want state=%d", cut, raw, state, err, inspectErr, wantState)
		}
		if wantState == ftlmappingrecordpage.Committed && raw.Bytes != payload {
			t.Fatalf("cut=%+v committed checkpoint bytes=%x want=%x", cut, raw.Bytes, payload)
		}
	}
	if len(cuts) != 56 {
		t.Fatalf("cut transitions=%d, want 56", len(cuts))
	}
	device := newMetadataDevice(t, 1, 4, 2)
	before := device.Snapshot()
	next, receipt, err := ProgramCheckpointSlot(device, layout, ledger, profile, 1, 0, payload, ftlnandrelocation.Cut{
		Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: len(payload),
	})
	if err != nandpageprogramcuts.ErrInvalidCut || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(next.Snapshot(), before) {
		t.Fatalf("AfterPrefix(full width) = receipt=%#v err=%v; want zero/invalid cut", receipt, err)
	}
}

func modelCheckpointProgram(
	before ftlnandrelocation.Snapshot,
	physical int,
	payload [53]byte,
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
		copy(want.Pages[physical].Bytes, payload[:])
		want.Pages[physical].Programmed = true
		want.Map.PhysicalStatus[physical] = ftlpagemap.Stale
		receipt.Programmed = true
		state = ftlmappingrecordpage.Committed
	case nandpageprogramcuts.Complete:
		copy(want.Pages[physical].Bytes, payload[:])
		want.Pages[physical].Programmed = true
		want.Map.PhysicalStatus[physical] = ftlpagemap.Stale
		receipt.Programmed = true
		receipt.Acknowledged = true
		state = ftlmappingrecordpage.Committed
	}
	return want, receipt, state
}

func TestProgramCheckpointSlotPreservesGuardReadEnvelopePrecedence(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	valid := committedCheckpointPayload()
	spent := valid
	spent[52] = 0xff
	badMarker := valid
	badMarker[52] = 0x7f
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
		payload [53]byte
		cut     nandpageprogramcuts.Cut
		want    error
	}{
		{"layout before payload", device, zeroLayout, zeroLedger, profile, -1, -1, badMarker, nandpageprogramcuts.Cut{Kind: 255}, ftlmetadatalayout.ErrUnconfigured},
		{"ledger before payload", device, layout, zeroLedger, profile, -1, -1, badMarker, nandpageprogramcuts.Cut{Kind: 255}, ftlallocationretirement.ErrUnconfigured},
		{"device geometry before payload", wrongDevice, layout, ledger, profile, -1, -1, badMarker, nandpageprogramcuts.Cut{Kind: 255}, ErrGeometryMismatch},
		{"profile unconfigured", device, layout, ledger, nandinservicereadfaults.Profile{}, -1, -1, badMarker, nandpageprogramcuts.Cut{Kind: 255}, nandinservicereadfaults.ErrUnconfigured},
		{"profile geometry", device, layout, ledger, wrongProfile, -1, -1, badMarker, nandpageprogramcuts.Cut{Kind: 255}, ErrFaultProfileGeometryMismatch},
		{"signed block", device, layout, ledger, profile, -1, 0, badMarker, nandpageprogramcuts.Cut{Kind: 255}, nandinservicereadfaults.ErrBlock},
		{"signed page", device, layout, ledger, profile, 1, -1, badMarker, nandpageprogramcuts.Cut{Kind: 255}, nandinservicereadfaults.ErrPage},
		{"unreserved block", device, layout, ledger, profile, 0, 0, badMarker, nandpageprogramcuts.Cut{Kind: 255}, ErrNotMetadataBlock},
		{"protected read before marker", device, layout, ledger, unavailable, 1, 0, badMarker, nandpageprogramcuts.Cut{Kind: 255}, nandinservicereadfaults.ErrBlockUnavailable},
		{"invalid marker", device, layout, ledger, profile, 1, 0, badMarker, nandpageprogramcuts.Cut{Kind: 255}, ftlmappingrecordpage.ErrCommitMarker},
		{"spent payload", device, layout, ledger, profile, 1, 0, spent, nandpageprogramcuts.Cut{Kind: 255}, ErrCheckpointPayloadSpent},
		{"lower cut after envelope", device, layout, ledger, profile, 1, 0, valid, nandpageprogramcuts.Cut{Kind: 255}, nandpageprogramcuts.ErrInvalidCut},
	}
	for _, test := range cases {
		t.Run(test.name, func(t *testing.T) {
			before := test.device.Snapshot()
			next, receipt, gotErr := ProgramCheckpointSlot(test.device, test.layout, test.ledger, test.profile, test.block, test.page, test.payload, ftlnandrelocation.Cut(test.cut))
			if gotErr != test.want || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(next.Snapshot(), before) {
				t.Fatalf("receipt=%#v err=%v want=%v", receipt, gotErr, test.want)
			}
		})
	}

	owned := newMetadataDevice(t, 6, 8, 2)
	for logical := int64(0); logical < 6; logical++ {
		var writeErr error
		owned, _, writeErr = owned.Write(logical, erasedMetadataPayload(), ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
		if writeErr != nil {
			t.Fatal(writeErr)
		}
	}
	wideLayout, wideLedger, wideProfile := newMetadataStack(t, 4, 8, 2, []int64{1, 2})
	wideProfile, err = wideProfile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	before := owned.Snapshot()
	got, receipt, gotErr := ProgramCheckpointSlot(owned, wideLayout, wideLedger, wideProfile, 2, 0, badMarker, ftlnandrelocation.Cut{Kind: 255})
	var ownerError MetadataBlockHasOwners
	if !errors.As(gotErr, &ownerError) || ownerError.Block != 1 || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(got.Snapshot(), before) {
		t.Fatalf("reserved-owner precedence receipt=%#v err=%v", receipt, gotErr)
	}
}

func TestProgramCheckpointSlotForwardsOccupiedAndTypedPayloadRefusals(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	valid := committedCheckpointPayload()
	device, _, err := ProgramCheckpointSlot(device, layout, ledger, profile, 1, 0, valid, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nil {
		t.Fatal(err)
	}
	before := device.Snapshot()
	next, receipt, err := ProgramCheckpointSlot(device, layout, ledger, profile, 1, 0, valid, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != ftlpagemap.ErrPhysicalPageUnavailable || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(next.Snapshot(), before) {
		t.Fatalf("occupied lower refusal receipt=%#v err=%v", receipt, err)
	}
}

func TestProgramCheckpointSlotReceiptMatchesLowerDevice(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	device := newMetadataDevice(t, 1, 4, 2)
	payload := committedCheckpointPayload()
	cut := nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia}
	want, wantReceipt, _ := modelCheckpointProgram(device.Snapshot(), 2, payload, cut)
	got, receipt, err := ProgramCheckpointSlot(device, layout, ledger, profile, 1, 0, payload, ftlnandrelocation.Cut(cut))
	if err != nil || receipt != wantReceipt || !reflect.DeepEqual(got.Snapshot(), want) {
		t.Fatalf("full-payload cut receipt=%#v err=%v", receipt, err)
	}
}

func TestCleanProgramCheckpointSlotUsesOwnerFenceControl(t *testing.T) {
	device := newMetadataDevice(t, 6, 8, 2)
	for logical := int64(0); logical < 6; logical++ {
		var err error
		device, _, err = device.Write(logical, erasedMetadataPayload(), ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
		if err != nil {
			t.Fatal(err)
		}
	}
	layout, ledger, profile := newMetadataStack(t, 4, 8, 2, []int64{1, 2})
	got, receipt, err := ProgramCheckpointSlot(device, layout, ledger, profile, 2, 0, committedCheckpointPayload(), ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	var ownerError MetadataBlockHasOwners
	if !errors.As(err, &ownerError) || ownerError.Block != 1 || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) {
		t.Fatalf("checkpoint program accepted live reserved metadata owner: result=%v receipt=%#v err=%v", !sameSnapshot(got.Snapshot(), device.Snapshot()), receipt, err)
	}
}

func TestCleanProgramCheckpointSlotChecksProtectedReadControl(t *testing.T) {
	layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
	profile, err := profile.MarkUnavailable(1)
	if err != nil {
		t.Fatal(err)
	}
	device := newMetadataDevice(t, 1, 4, 2)
	invalidMarker := committedCheckpointPayload()
	invalidMarker[52] = 0x71
	got, receipt, err := ProgramCheckpointSlot(device, layout, ledger, profile, 1, 0, invalidMarker, ftlnandrelocation.Cut{Kind: nandpageprogramcuts.Complete})
	if err != nandinservicereadfaults.ErrBlockUnavailable || receipt != (ftlnandrelocation.UnownedProgramReceipt{}) {
		t.Fatalf("protected read must precede checkpoint marker: result=%#v receipt=%#v err=%v", got.Snapshot(), receipt, err)
	}
}

func FuzzProgramCheckpointSlot(f *testing.F) {
	f.Add(byte(0x11), byte(0), byte(nandpageprogramcuts.Complete), byte(0), false)
	f.Add(byte(0x72), byte(0xff), byte(nandpageprogramcuts.AfterPrefix), byte(52), false)
	f.Add(byte(0), byte(1), byte(nandpageprogramcuts.BeforeAccept), byte(0), true)
	f.Fuzz(func(t *testing.T, first, marker, cutByte, prefixByte byte, unavailable bool) {
		layout, ledger, profile := newMetadataStack(t, 2, 4, 2, []int64{1})
		device := newMetadataDevice(t, 1, 4, 2)
		payload := committedCheckpointPayload()
		payload[0] = first
		payload[52] = marker
		cut := nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.CutKind(cutByte % 4)}
		if cut.Kind == nandpageprogramcuts.AfterPrefix {
			cut.PrefixBytes = int(prefixByte % 53)
		}
		if unavailable {
			var err error
			profile, err = profile.MarkUnavailable(1)
			if err != nil {
				t.Fatal(err)
			}
		}
		before := device.Snapshot()
		next, receipt, err := ProgramCheckpointSlot(device, layout, ledger, profile, 1, 0, payload, ftlnandrelocation.Cut(cut))
		var want error
		if unavailable {
			want = nandinservicereadfaults.ErrBlockUnavailable
		} else if marker == 0xff {
			want = ErrCheckpointPayloadSpent
		} else if marker != 0 {
			want = ftlmappingrecordpage.ErrCommitMarker
		}
		if err != want {
			t.Fatalf("marker=%02x cut=%+v unavailable=%v error=%v want=%v", marker, cut, unavailable, err, want)
		}
		if want != nil {
			if receipt != (ftlnandrelocation.UnownedProgramReceipt{}) || !sameSnapshot(next.Snapshot(), before) {
				t.Fatalf("refusal mutated device or returned receipt: %#v", receipt)
			}
			return
		}
		wantSnapshot, wantReceipt, _ := modelCheckpointProgram(before, 2, payload, cut)
		if receipt != wantReceipt || !reflect.DeepEqual(next.Snapshot(), wantSnapshot) {
			t.Fatalf("marker=%02x cut=%+v receipt=%#v want=%#v", marker, cut, receipt, wantReceipt)
		}
		if !sameSnapshot(device.Snapshot(), before) {
			t.Fatal("accepted cut changed predecessor")
		}
	})
}
