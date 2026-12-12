package storageleveldblogtailrepair

import (
	"errors"
	"fmt"
	"reflect"
	"testing"
)

var errDevice = errors.New("device effect failed")

type fakeDevice struct {
	events        []string
	truncateErr   error
	truncateAfter bool
	syncErr       error
	syncAfter     bool
	bytes         []byte
	synced        bool
}

func (device *fakeDevice) Truncate(size int64) error {
	device.events = append(device.events, "truncate")
	if device.truncateErr != nil && !device.truncateAfter {
		return device.truncateErr
	}
	device.bytes = append([]byte(nil), device.bytes[:size]...)
	return device.truncateErr
}

func (device *fakeDevice) Sync() error {
	device.events = append(device.events, "sync")
	if device.syncErr != nil && !device.syncAfter {
		return device.syncErr
	}
	device.synced = true
	return device.syncErr
}

func TestRepairTruncatesThenSyncsOnce(t *testing.T) {
	device := &fakeDevice{bytes: []byte("complete+torn")}
	receipt, err := Repair(device, int64(len(device.bytes)), int64(len("complete")))
	if err != nil || receipt != (Receipt{Stage: StageReady, AppendEnd: int64(len("complete")), Truncated: true}) {
		t.Fatalf("repair=(%+v,%v)", receipt, err)
	}
	if !reflect.DeepEqual(device.events, []string{"truncate", "sync"}) || string(device.bytes) != "complete" {
		t.Fatalf("effects=%v bytes=%q", device.events, device.bytes)
	}
}

func TestRepairSyncsUnchangedExtentExactlyOnce(t *testing.T) {
	for _, extent := range []int64{0, 8} {
		t.Run(fmt.Sprintf("extent-%d", extent), func(t *testing.T) {
			device := &fakeDevice{}
			receipt, err := Repair(device, extent, extent)
			if err != nil || receipt != (Receipt{Stage: StageReady, AppendEnd: extent}) {
				t.Fatalf("repair=(%+v,%v)", receipt, err)
			}
			if !reflect.DeepEqual(device.events, []string{"sync"}) {
				t.Fatalf("effects=%v", device.events)
			}
		})
	}
}

func TestRepairPreflightRefusesNilAndInvalidExtentsWithoutEffects(t *testing.T) {
	var typedNil *fakeDevice
	for _, test := range []struct {
		name string
		dev  Device
		size int64
		end  int64
		want error
	}{
		{"nil device", nil, 10, 5, ErrNilDevice},
		{"typed nil device", typedNil, 10, 5, ErrNilDevice},
		{"negative size", &fakeDevice{}, -1, 0, ErrInvalidExtent},
		{"negative end", &fakeDevice{}, 4, -1, ErrInvalidExtent},
		{"end beyond size", &fakeDevice{}, 4, 5, ErrInvalidExtent},
	} {
		t.Run(test.name, func(t *testing.T) {
			before, ok := test.dev.(*fakeDevice)
			receipt, err := Repair(test.dev, test.size, test.end)
			if err != test.want || receipt != (Receipt{Stage: StageNoEffects}) {
				t.Fatalf("Repair=(%+v,%v), want no effects and %v", receipt, err, test.want)
			}
			if ok && before != nil && len(before.events) != 0 {
				t.Fatalf("preflight invoked device: %v", before.events)
			}
		})
	}
}

func TestRepairTruncateErrorStopsBeforeSyncAndPreservesRawError(t *testing.T) {
	for _, after := range []bool{false, true} {
		device := &fakeDevice{bytes: []byte("tail"), truncateErr: errDevice, truncateAfter: after}
		receipt, err := Repair(device, 4, 2)
		if err != errDevice || receipt != (Receipt{Stage: StageTruncateAttempted, AppendEnd: 2}) {
			t.Fatalf("after=%t repair=(%+v,%v)", after, receipt, err)
		}
		if !reflect.DeepEqual(device.events, []string{"truncate"}) {
			t.Fatalf("after=%t effects=%v", after, device.events)
		}
	}
}

func TestRepairSyncErrorPreservesTruncateReceiptAndRawError(t *testing.T) {
	for _, after := range []bool{false, true} {
		device := &fakeDevice{bytes: []byte("tail"), syncErr: errDevice, syncAfter: after}
		receipt, err := Repair(device, 4, 2)
		want := Receipt{Stage: StageSyncUncertain, AppendEnd: 2, Truncated: true}
		if err != errDevice || receipt != want {
			t.Fatalf("after=%t repair=(%+v,%v), want (%+v,%v)", after, receipt, err, want, errDevice)
		}
		if !reflect.DeepEqual(device.events, []string{"truncate", "sync"}) || device.synced != after {
			t.Fatalf("after=%t effects=%v synced=%t", after, device.events, device.synced)
		}
	}
}

func TestRepairDoesNotRetryAfterRefusedCall(t *testing.T) {
	device := &fakeDevice{bytes: []byte("tail"), truncateErr: errDevice}
	if _, err := Repair(device, 4, 2); err != errDevice {
		t.Fatalf("first repair error=%v", err)
	}
	device.truncateErr = nil
	if !reflect.DeepEqual(device.events, []string{"truncate"}) {
		t.Fatalf("Repair itself retried after refusal: %v", device.events)
	}
}

func FuzzRepairBoundedEffects(f *testing.F) {
	for _, seed := range []struct{ size, end, failure, after uint8 }{
		{0, 0, 0, 0}, {8, 4, 0, 0}, {8, 8, 0, 0}, {8, 4, 1, 0}, {8, 4, 1, 1}, {8, 4, 2, 0}, {4, 8, 0, 0},
	} {
		f.Add(seed.size, seed.end, seed.failure, seed.after)
	}
	f.Fuzz(func(t *testing.T, size, end, failure, after uint8) {
		if size > 64 || end > 64 || failure > 2 || after > 1 {
			t.Skip()
		}
		device := &fakeDevice{bytes: make([]byte, size)}
		if failure == 1 {
			device.truncateErr = errDevice
			device.truncateAfter = after == 1
		}
		if failure == 2 {
			device.syncErr = errDevice
			device.syncAfter = after == 1
		}
		receipt, err := Repair(device, int64(size), int64(end))
		if end > size {
			if err != ErrInvalidExtent || receipt != (Receipt{Stage: StageNoEffects}) || len(device.events) != 0 {
				t.Fatalf("invalid end result=(%+v,%v) effects=%v", receipt, err, device.events)
			}
			return
		}
		if failure == 1 && end < size {
			if err != errDevice || receipt != (Receipt{Stage: StageTruncateAttempted, AppendEnd: int64(end)}) || !reflect.DeepEqual(device.events, []string{"truncate"}) {
				t.Fatalf("truncate failure=(%+v,%v), events=%v", receipt, err, device.events)
			}
			return
		}
		if failure == 2 {
			want := Receipt{Stage: StageSyncUncertain, AppendEnd: int64(end), Truncated: end < size}
			if err != errDevice || receipt != want || device.events[len(device.events)-1] != "sync" || device.synced != (after == 1) {
				t.Fatalf("sync failure=(%+v,%v), want=%+v events=%v", receipt, err, want, device.events)
			}
			return
		}
		want := Receipt{Stage: StageReady, AppendEnd: int64(end), Truncated: end < size}
		if err != nil || receipt != want || device.events[len(device.events)-1] != "sync" || !device.synced {
			t.Fatalf("success=(%+v,%v), want=%+v events=%v", receipt, err, want, device.events)
		}
	})
}
