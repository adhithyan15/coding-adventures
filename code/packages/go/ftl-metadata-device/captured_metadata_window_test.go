package ftlmetadatadevice

import (
	"errors"
	"reflect"
	"testing"

	ftlmetadatalayout "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-layout"
	ftlmetadatareplayorder "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-replay-order"
	ftlmetadataslotreader "github.com/adhithyan15/coding-adventures/code/packages/go/ftl-metadata-slot-reader"
	nandblockerasecuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-block-erase-cuts"
	nandinservicereadfaults "github.com/adhithyan15/coding-adventures/code/packages/go/nand-in-service-read-faults"
	nandpageprogramcuts "github.com/adhithyan15/coding-adventures/code/packages/go/nand-page-program-cuts"
)

func TestReadCapturedMetadataWindowGeometryAndProfilePrecedence(t *testing.T) {
	layout, ledger, profile := metadataWindowStack(t)
	device := metadataWindowDevice(t)
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	if got, gotErr := ReadCapturedMetadataWindow(media, ftlmetadatalayout.Layout{}, nandinservicereadfaults.Profile{}); gotErr != ftlmetadatalayout.ErrUnconfigured || !reflect.DeepEqual(got, MetadataAppendWindow{}) {
		t.Fatalf("layout precedes capture/profile: window=%+v err=%v", got, gotErr)
	}
	wrongBlocks, err := ftlmetadatalayout.New(4, 2, []int64{0, 2})
	if err != nil {
		t.Fatal(err)
	}
	if got, gotErr := ReadCapturedMetadataWindow(media, wrongBlocks, nandinservicereadfaults.Profile{}); gotErr != ErrGeometryMismatch || !reflect.DeepEqual(got, MetadataAppendWindow{}) {
		t.Fatalf("capture block count precedes profile: window=%+v err=%v", got, gotErr)
	}
	wrongWidth, err := ftlmetadatalayout.New(3, 3, []int64{0, 2})
	if err != nil {
		t.Fatal(err)
	}
	if got, gotErr := ReadCapturedMetadataWindow(media, wrongWidth, profile); gotErr != ErrGeometryMismatch || !reflect.DeepEqual(got, MetadataAppendWindow{}) {
		t.Fatalf("capture page width mismatch: window=%+v err=%v", got, gotErr)
	}
	if got, gotErr := ReadCapturedMetadataWindow(media, layout, nandinservicereadfaults.Profile{}); gotErr != nandinservicereadfaults.ErrUnconfigured || !reflect.DeepEqual(got, MetadataAppendWindow{}) {
		t.Fatalf("profile configuration error: window=%+v err=%v", got, gotErr)
	}
	wrongProfile, err := nandinservicereadfaults.New(3, 3)
	if err != nil {
		t.Fatal(err)
	}
	if got, gotErr := ReadCapturedMetadataWindow(media, layout, wrongProfile); gotErr != ErrFaultProfileGeometryMismatch || !reflect.DeepEqual(got, MetadataAppendWindow{}) {
		t.Fatalf("profile geometry error: window=%+v err=%v", got, gotErr)
	}
	want, wantErr := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
	got, gotErr := ReadCapturedMetadataWindow(media, layout, profile)
	if gotErr != wantErr || !sameWindow(got, want) {
		t.Fatalf("blank raw parity window=%+v/%v installed=%+v/%v", got, gotErr, want, wantErr)
	}
}

func TestReadCapturedMetadataWindowPreservesTailReadAndFirstError(t *testing.T) {
	layout, ledger, profile := metadataWindowStack(t)
	device := metadataWindowDevice(t)
	device, _ = programWindowMapping(t, device, layout, ledger, profile, 0, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	unavailable, err := profile.MarkUnavailable(2)
	if err != nil {
		t.Fatal(err)
	}
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	if got, gotErr := ReadCapturedMetadataWindow(media, layout, unavailable); gotErr != nandinservicereadfaults.ErrBlockUnavailable || !reflect.DeepEqual(got, MetadataAppendWindow{}) {
		t.Fatalf("erased suffix still read: window=%+v err=%v", got, gotErr)
	}

	device, _ = programWindowMapping(t, device, layout, ledger, profile, 0, 1, 3, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	media, err = device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	got, gotErr := ReadCapturedMetadataWindow(media, layout, unavailable)
	if !errors.Is(gotErr, ftlmetadatareplayorder.ErrGap) || !reflect.DeepEqual(got, MetadataAppendWindow{}) {
		t.Fatalf("earlier sequence refusal must beat later unreadable block: window=%+v err=%v", got, gotErr)
	}
}

func TestReadCapturedMetadataWindowHandlesDuplicatesIncompleteAndMalformed(t *testing.T) {
	layout, ledger, profile := metadataWindowStack(t)
	device := metadataWindowDevice(t)
	device, _ = programWindowMapping(t, device, layout, ledger, profile, 0, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	device, _ = programWindowMapping(t, device, layout, ledger, profile, 0, 1, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.Complete})
	device, _ = programWindowMapping(t, device, layout, ledger, profile, 2, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterMedia})
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	want, wantErr := ReadAppendOnlyMetadataWindow(device, layout, ledger, profile)
	got, gotErr := ReadCapturedMetadataWindow(media, layout, profile)
	if gotErr != wantErr || !sameWindow(got, want) || gotErr != nil || len(got.Accepted) != 1 || !got.HasNext || got.Next != (MetadataSlotAddress{Block: 2, Page: 1}) {
		t.Fatalf("duplicate retry parity window=%+v/%v installed=%+v/%v", got, gotErr, want, wantErr)
	}
	got.Accepted[0].Slot.Mapping.Sequence = 9
	again, againErr := ReadCapturedMetadataWindow(media, layout, profile)
	if againErr != nil || again.Accepted[0].Slot.Mapping.Sequence != 1 {
		t.Fatalf("raw capture/result alias: window=%+v err=%v", again, againErr)
	}

	// A captured partial program is a spent slot, not a malformed committed frame.
	spentDevice := metadataWindowDevice(t)
	spentDevice, _ = programWindowMapping(t, spentDevice, layout, ledger, profile, 0, 0, 1, nandpageprogramcuts.Cut{Kind: nandpageprogramcuts.AfterPrefix, PrefixBytes: 4})
	spentMedia, err := spentDevice.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	spent, spentErr := ReadCapturedMetadataWindow(spentMedia, layout, profile)
	if spentErr != nil || len(spent.Accepted) != 0 || !spent.HasNext || spent.Next != (MetadataSlotAddress{Block: 0, Page: 1}) {
		t.Fatalf("spent partial frame window=%+v err=%v", spent, spentErr)
	}

	badMedia := media
	badMedia.Blocks = append([]nandblockerasecuts.Block(nil), media.Blocks...)
	badMedia.Blocks[0].Pages = append([]nandblockerasecuts.Page(nil), media.Blocks[0].Pages...)
	badMedia.Blocks[0].Pages[0].Bytes = append([]byte(nil), media.Blocks[0].Pages[0].Bytes...)
	badMedia.Blocks[0].Pages[0].Bytes[0] ^= 1
	if got, gotErr := ReadCapturedMetadataWindow(badMedia, layout, profile); gotErr == nil || !reflect.DeepEqual(got, MetadataAppendWindow{}) {
		t.Fatalf("malformed committed frame window=%+v err=%v", got, gotErr)
	}
	if media.Blocks[0].Pages[0].Bytes[0] == badMedia.Blocks[0].Pages[0].Bytes[0] {
		t.Fatal("malformed-capture mutation aliased the original capture")
	}
}

func TestReadCapturedMetadataWindowPropagatesBlockShapeRefusal(t *testing.T) {
	layout, _, profile := metadataWindowStack(t)
	device := metadataWindowDevice(t)
	media, err := device.ObserveMedia()
	if err != nil {
		t.Fatal(err)
	}
	media.Blocks[0].IncompleteErase = true
	if got, gotErr := ReadCapturedMetadataWindow(media, layout, profile); gotErr != ftlmetadataslotreader.ErrIncompleteErase || !reflect.DeepEqual(got, MetadataAppendWindow{}) {
		t.Fatalf("incomplete reserved block window=%+v err=%v", got, gotErr)
	}
}
