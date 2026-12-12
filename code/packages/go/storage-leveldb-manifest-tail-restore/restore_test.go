package storageleveldbmanifesttailrestore

import (
	"bytes"
	"errors"
	"io"
	"reflect"
	"testing"

	storageexactreadat "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exact-read-at"
	storageleveldbheldversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-held-version-recovery"
	storageleveldblogfragment "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-fragment"
	storageleveldblogtailrepair "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-log-tail-repair"
	storageleveldbversionedit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit"
	storageleveldbversioneditentry "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-edit-entry"
	storageleveldbversionrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-recovery"
	storageleveldbversionscalars "github.com/adhithyan15/coding-adventures/code/packages/go/storage-leveldb-version-scalars"
)

var errDevice = errors.New("manifest tail device failure")

type memoryDevice struct {
	working       []byte
	durable       []byte
	events        []string
	readErr       error
	truncateErr   error
	truncateAfter bool
	syncErr       error
	syncAfter     bool
}

func (device *memoryDevice) ReadAt(dst []byte, offset int64) (int, error) {
	device.events = append(device.events, "read")
	if device.readErr != nil {
		return 0, device.readErr
	}
	return bytes.NewReader(device.working).ReadAt(dst, offset)
}

func (device *memoryDevice) Truncate(size int64) error {
	device.events = append(device.events, "truncate")
	if device.truncateErr != nil && !device.truncateAfter {
		return device.truncateErr
	}
	device.working = append([]byte(nil), device.working[:size]...)
	return device.truncateErr
}

func (device *memoryDevice) Sync() error {
	device.events = append(device.events, "sync")
	if device.syncErr != nil && !device.syncAfter {
		return device.syncErr
	}
	device.durable = append([]byte(nil), device.working...)
	return device.syncErr
}

func TestRestoreCleanManifestReturnsSnapshotAndSyncsUnchangedExtent(t *testing.T) {
	image := manifestImage(t, completeEdit("cmp"), storageleveldbversionedit.Edit{LastSequence: number(90)})
	device := &memoryDevice{working: image, durable: bytes.Clone(image)}
	snapshot, receipt, err := Restore(device, int64(len(image)), "cmp", standardLimits())
	if err != nil || receipt != (storageleveldblogtailrepair.Receipt{Stage: storageleveldblogtailrepair.StageReady, AppendEnd: int64(len(image))}) {
		t.Fatalf("Restore=(%#v,%+v,%v)", snapshot, receipt, err)
	}
	if snapshot.Counters.LastSequence != 90 || snapshot.Counters.NextFileNumber != 100 || !bytes.Equal(device.working, image) {
		t.Fatalf("restored state=%#v bytes match=%v", snapshot.Counters, bytes.Equal(device.working, image))
	}
	if count(device.events, "truncate") != 0 || count(device.events, "sync") != 1 || device.events[len(device.events)-1] != "sync" {
		t.Fatalf("physical effects=%v", device.events)
	}
}

func TestRestoreTornTailTruncatesBeforeSyncAndReturnsSnapshot(t *testing.T) {
	valid := manifestImage(t, completeEdit("cmp"))
	partial, err := storageleveldblogfragment.Encode(int64(len(valid)), storageleveldblogfragment.First, []byte("torn tail"))
	if err != nil {
		t.Fatal(err)
	}
	image := append(bytes.Clone(valid), partial...)
	device := &memoryDevice{working: image, durable: bytes.Clone(image)}
	snapshot, receipt, err := Restore(device, int64(len(image)), "cmp", standardLimits())
	want := storageleveldblogtailrepair.Receipt{Stage: storageleveldblogtailrepair.StageReady, AppendEnd: int64(len(valid)), Truncated: true}
	if err != nil || receipt != want || snapshot.Counters.LastSequence != 77 {
		t.Fatalf("Restore=(%#v,%+v,%v), want receipt=%+v", snapshot, receipt, err, want)
	}
	if !bytes.Equal(device.working, valid) || !bytes.Equal(device.durable, valid) || !reflect.DeepEqual(device.events[len(device.events)-2:], []string{"truncate", "sync"}) {
		t.Fatalf("repaired bytes/effects len=%d durable=%d events=%v", len(device.working), len(device.durable), device.events)
	}
}

func TestRestoreSemanticAndReplayErrorsHaveNoPhysicalEffects(t *testing.T) {
	valid := manifestImage(t, completeEdit("cmp"))
	invalid := rawFrame(t, int64(len(valid)), []byte{0x7f})
	for _, test := range []struct {
		name  string
		image []byte
		cmp   string
		fault error
	}{
		{"comparator refusal", valid, "wrong", storageleveldbversionscalars.ErrComparatorMismatch},
		{"invalid complete edit after valid prefix", append(bytes.Clone(valid), invalid...), "cmp", storageleveldbversioneditentry.ErrUnknownTag},
		{"missing required counter", manifestImage(t, storageleveldbversionedit.Edit{Comparator: storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte("cmp")}}), "cmp", storageleveldbversionscalars.ErrMissingNextFileNumber},
	} {
		t.Run(test.name, func(t *testing.T) {
			device := &memoryDevice{working: test.image, durable: bytes.Clone(test.image)}
			snapshot, receipt, err := Restore(device, int64(len(test.image)), test.cmp, standardLimits())
			if err != test.fault || !reflect.DeepEqual(snapshot, storageleveldbversionrecovery.Snapshot{}) || receipt != (storageleveldblogtailrepair.Receipt{Stage: storageleveldblogtailrepair.StageNoEffects}) {
				t.Fatalf("Restore refusal=(%#v,%+v,%v), want %v", snapshot, receipt, err, test.fault)
			}
			if count(device.events, "truncate") != 0 || count(device.events, "sync") != 0 {
				t.Fatalf("preflight refusal mutated device: %v", device.events)
			}
		})
	}
}

func TestRestoreTruncateFailureWithholdsSnapshotAndStopsBeforeSync(t *testing.T) {
	valid := manifestImage(t, completeEdit("cmp"))
	partial, err := storageleveldblogfragment.Encode(int64(len(valid)), storageleveldblogfragment.First, []byte("tail"))
	if err != nil {
		t.Fatal(err)
	}
	for _, after := range []bool{false, true} {
		image := append(bytes.Clone(valid), partial...)
		device := &memoryDevice{working: image, durable: bytes.Clone(image), truncateErr: errDevice, truncateAfter: after}
		snapshot, receipt, err := Restore(device, int64(len(image)), "cmp", standardLimits())
		want := storageleveldblogtailrepair.Receipt{Stage: storageleveldblogtailrepair.StageTruncateAttempted, AppendEnd: int64(len(valid))}
		if err != errDevice || receipt != want || !reflect.DeepEqual(snapshot, storageleveldbversionrecovery.Snapshot{}) {
			t.Fatalf("after=%t Restore=(%#v,%+v,%v), want zero result and %+v", after, snapshot, receipt, err, want)
		}
		if !reflect.DeepEqual(device.events[len(device.events)-1:], []string{"truncate"}) || count(device.events, "sync") != 0 {
			t.Fatalf("after=%t effects=%v", after, device.events)
		}
	}
}

func TestRestoreSyncFailureWithholdsSnapshotAndPreservesReceipt(t *testing.T) {
	valid := manifestImage(t, completeEdit("cmp"))
	partial, err := storageleveldblogfragment.Encode(int64(len(valid)), storageleveldblogfragment.First, []byte("tail"))
	if err != nil {
		t.Fatal(err)
	}
	for _, after := range []bool{false, true} {
		image := append(bytes.Clone(valid), partial...)
		device := &memoryDevice{working: image, durable: bytes.Clone(image), syncErr: errDevice, syncAfter: after}
		snapshot, receipt, err := Restore(device, int64(len(image)), "cmp", standardLimits())
		want := storageleveldblogtailrepair.Receipt{Stage: storageleveldblogtailrepair.StageSyncUncertain, AppendEnd: int64(len(valid)), Truncated: true}
		if err != errDevice || receipt != want || !reflect.DeepEqual(snapshot, storageleveldbversionrecovery.Snapshot{}) {
			t.Fatalf("after=%t Restore=(%#v,%+v,%v), want zero result and %+v", after, snapshot, receipt, err, want)
		}
		if !reflect.DeepEqual(device.events[len(device.events)-2:], []string{"truncate", "sync"}) {
			t.Fatalf("after=%t effects=%v", after, device.events)
		}
	}
}

func TestRestoreNilTypedNilAndReadFailurePreserveAdmissionError(t *testing.T) {
	if snapshot, receipt, err := Restore(nil, 0, "cmp", standardLimits()); err != storageexactreadat.ErrNilReader || !reflect.DeepEqual(snapshot, storageleveldbversionrecovery.Snapshot{}) || receipt.Stage != storageleveldblogtailrepair.StageNoEffects {
		t.Fatalf("nil Restore=(%#v,%+v,%v)", snapshot, receipt, err)
	}
	var typedNil *memoryDevice
	if snapshot, receipt, err := Restore(typedNil, 0, "cmp", standardLimits()); err != storageexactreadat.ErrNilReader || !reflect.DeepEqual(snapshot, storageleveldbversionrecovery.Snapshot{}) || receipt.Stage != storageleveldblogtailrepair.StageNoEffects {
		t.Fatalf("typed nil Restore=(%#v,%+v,%v)", snapshot, receipt, err)
	}
	device := &memoryDevice{working: manifestImage(t, completeEdit("cmp")), readErr: errDevice}
	if snapshot, receipt, err := Restore(device, int64(len(device.working)), "cmp", standardLimits()); err != errDevice || !reflect.DeepEqual(snapshot, storageleveldbversionrecovery.Snapshot{}) || receipt != (storageleveldblogtailrepair.Receipt{Stage: storageleveldblogtailrepair.StageNoEffects}) {
		t.Fatalf("read failure=(%#v,%+v,%v)", snapshot, receipt, err)
	}
	if count(device.events, "truncate") != 0 || count(device.events, "sync") != 0 {
		t.Fatalf("read refusal effects=%v", device.events)
	}
}

func FuzzRestoreBoundedRecoveryAndPhysicalStages(f *testing.F) {
	for _, seed := range []struct {
		suffix  []byte
		failure uint8
	}{
		{nil, 0}, {[]byte("torn"), 0}, {[]byte{0x7f}, 0}, {[]byte("tail"), 1}, {[]byte("tail"), 2}, {nil, 3}, {nil, 4},
	} {
		f.Add(seed.suffix, seed.failure)
	}
	f.Fuzz(func(t *testing.T, suffix []byte, failure uint8) {
		if len(suffix) > 128 || failure > 4 {
			t.Skip()
		}
		valid := manifestImage(t, completeEdit("cmp"))
		image := append(bytes.Clone(valid), suffix...)
		device := &memoryDevice{working: image, durable: bytes.Clone(image)}
		switch failure {
		case 1:
			device.truncateErr = errDevice
		case 2:
			device.truncateErr = errDevice
			device.truncateAfter = true
		case 3:
			device.syncErr = errDevice
		case 4:
			device.syncErr = errDevice
			device.syncAfter = true
		}
		snapshot, receipt, err := Restore(device, int64(len(image)), "cmp", standardLimits())
		if err == nil {
			if receipt.Stage != storageleveldblogtailrepair.StageReady || snapshot.Counters.LastSequence != 77 || receipt.AppendEnd > int64(len(image)) {
				t.Fatalf("successful outcome=(%#v,%+v,%v)", snapshot, receipt, err)
			}
			if count(device.events, "sync") != 1 || !bytes.Equal(device.working, device.durable) {
				t.Fatalf("success did not finish one durability barrier: %v", device.events)
			}
			return
		}
		if !reflect.DeepEqual(snapshot, storageleveldbversionrecovery.Snapshot{}) {
			t.Fatalf("error exposed partial snapshot: %#v, %v", snapshot, err)
		}
		switch receipt.Stage {
		case storageleveldblogtailrepair.StageNoEffects:
			if count(device.events, "truncate") != 0 || count(device.events, "sync") != 0 {
				t.Fatalf("admission refusal had effects: %+v %v", receipt, device.events)
			}
		case storageleveldblogtailrepair.StageTruncateAttempted:
			if err != errDevice || receipt.AppendEnd > int64(len(image)) || count(device.events, "sync") != 0 || device.events[len(device.events)-1] != "truncate" {
				t.Fatalf("truncate refusal=(%+v,%v) events=%v", receipt, err, device.events)
			}
		case storageleveldblogtailrepair.StageSyncUncertain:
			if err != errDevice || receipt.AppendEnd > int64(len(image)) || count(device.events, "sync") != 1 || device.events[len(device.events)-1] != "sync" {
				t.Fatalf("sync refusal=(%+v,%v) events=%v", receipt, err, device.events)
			}
		default:
			t.Fatalf("error returned terminal stage: %+v %v", receipt, err)
		}
	})
}

func standardLimits() storageleveldbheldversionrecovery.Limits {
	return storageleveldbheldversionrecovery.Limits{MaxRecordBytes: 4096, MaxEntries: 128, MaxFieldBytes: 4096}
}

func completeEdit(comparator string) storageleveldbversionedit.Edit {
	return storageleveldbversionedit.Edit{
		Comparator:     storageleveldbversionedit.OptionalBytes{Present: true, Value: []byte(comparator)},
		NextFileNumber: number(100),
		LogNumber:      number(4),
		LastSequence:   number(77),
	}
}

func number(value uint64) storageleveldbversionedit.OptionalNumber {
	return storageleveldbversionedit.OptionalNumber{Present: true, Value: value}
}

func manifestImage(t *testing.T, edits ...storageleveldbversionedit.Edit) []byte {
	t.Helper()
	var image []byte
	for _, edit := range edits {
		payload, err := storageleveldbversionedit.Encode(edit, 256, 4096)
		if err != nil {
			t.Fatal(err)
		}
		frame, err := storageleveldblogfragment.Encode(int64(len(image)), storageleveldblogfragment.Full, payload)
		if err != nil {
			t.Fatal(err)
		}
		image = append(image, frame...)
	}
	return image
}

func rawFrame(t *testing.T, offset int64, payload []byte) []byte {
	t.Helper()
	frame, err := storageleveldblogfragment.Encode(offset, storageleveldblogfragment.Full, payload)
	if err != nil {
		t.Fatal(err)
	}
	return frame
}

func count(events []string, want string) int {
	result := 0
	for _, event := range events {
		if event == want {
			result++
		}
	}
	return result
}

var _ io.ReaderAt = (*memoryDevice)(nil)
