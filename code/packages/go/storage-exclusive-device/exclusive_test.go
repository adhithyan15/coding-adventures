package storageexclusivedevice

import (
	"context"
	"encoding/binary"
	"errors"
	"reflect"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-block-device"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageparallelworkers "github.com/adhithyan15/coding-adventures/code/packages/go/storage-parallel-workers"
)

var errOperation = errors.New("operation refused")

func await[T any](t *testing.T, ch <-chan T) T {
	t.Helper()
	select {
	case value := <-ch:
		return value
	case <-time.After(5 * time.Second):
		t.Fatal("timed out waiting for channel event")
		var zero T
		return zero
	}
}

type countedDevice struct {
	inner   blockdevicecontract.Device
	reads   atomic.Int32
	writes  atomic.Int32
	flushes atomic.Int32
}

func (d *countedDevice) Geometry() blockdevicecontract.Geometry { return d.inner.Geometry() }
func (d *countedDevice) ReadBlock(id int64) ([]byte, error) {
	d.reads.Add(1)
	return d.inner.ReadBlock(id)
}
func (d *countedDevice) WriteBlock(id int64, data []byte) error {
	d.writes.Add(1)
	return d.inner.WriteBlock(id, data)
}
func (d *countedDevice) Flush() error {
	d.flushes.Add(1)
	return d.inner.Flush()
}

type typedNilDevice struct{}

func (*typedNilDevice) Geometry() blockdevicecontract.Geometry {
	return blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 1}
}
func (*typedNilDevice) ReadBlock(int64) ([]byte, error) { return nil, nil }
func (*typedNilDevice) WriteBlock(int64, []byte) error  { return nil }
func (*typedNilDevice) Flush() error                    { return nil }

type typedNilContext struct{}

func (*typedNilContext) Deadline() (time.Time, bool) { return time.Time{}, false }
func (*typedNilContext) Done() <-chan struct{}       { return nil }
func (*typedNilContext) Err() error                  { return nil }
func (*typedNilContext) Value(any) any               { return nil }

type signalingWaitContext struct {
	context.Context
	waiting chan struct{}
	once    sync.Once
}

func (c *signalingWaitContext) Done() <-chan struct{} {
	c.once.Do(func() { close(c.waiting) })
	return c.Context.Done()
}

type canceledAfterPermitContext struct {
	calls atomic.Int32
	done  chan struct{}
}

func (c *canceledAfterPermitContext) Deadline() (time.Time, bool) { return time.Time{}, false }
func (c *canceledAfterPermitContext) Done() <-chan struct{}       { return c.done }
func (c *canceledAfterPermitContext) Err() error {
	if c.calls.Add(1) == 2 {
		close(c.done)
		return context.Canceled
	}
	return nil
}
func (*canceledAfterPermitContext) Value(any) any { return nil }

func TestOpenValidatesAndRetainsDeviceWithoutBlockIO(t *testing.T) {
	memory, err := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 2, BytesPerBlock: 8})
	if err != nil {
		t.Fatal(err)
	}
	device := &countedDevice{inner: memory}
	gate, err := Open(device)
	if err != nil || gate == nil {
		t.Fatalf("Open=(%v,%v)", gate, err)
	}
	if device.reads.Load() != 0 || device.writes.Load() != 0 || device.flushes.Load() != 0 {
		t.Fatalf("Open performed I/O: reads/writes/flushes=%d/%d/%d", device.reads.Load(), device.writes.Load(), device.flushes.Load())
	}
	var absent blockdevicecontract.Device
	if gate, err := Open(absent); err != ErrDevice || gate != nil {
		t.Fatalf("nil Open=(%v,%v)", gate, err)
	}
	var typed blockdevicecontract.Device = (*typedNilDevice)(nil)
	if gate, err := Open(typed); err != ErrDevice || gate != nil {
		t.Fatalf("typed nil Open=(%v,%v)", gate, err)
	}
	if gate, err := Open(&countedDevice{inner: invalidGeometryDevice{}}); err != blockdevicecontract.ErrInvalidGeometry || gate != nil {
		t.Fatalf("invalid geometry Open=(%v,%v)", gate, err)
	}
}

type invalidGeometryDevice struct{}

func (invalidGeometryDevice) Geometry() blockdevicecontract.Geometry {
	return blockdevicecontract.Geometry{}
}
func (invalidGeometryDevice) ReadBlock(int64) ([]byte, error) { panic("unexpected read") }
func (invalidGeometryDevice) WriteBlock(int64, []byte) error  { panic("unexpected write") }
func (invalidGeometryDevice) Flush() error                    { panic("unexpected flush") }

func TestRunValidationOrderAndDeviceContextIdentity(t *testing.T) {
	memory, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 1})
	gate, err := Open(memory)
	if err != nil {
		t.Fatal(err)
	}
	var typed context.Context = (*typedNilContext)(nil)
	if err := (*Gate)(nil).Run(typed, nil); err != ErrContext {
		t.Fatalf("context precedence error=%v", err)
	}
	if err := (*Gate)(nil).Run(context.Background(), nil); err != ErrGate {
		t.Fatalf("gate precedence error=%v", err)
	}
	if err := gate.Run(context.Background(), nil); err != ErrOperation {
		t.Fatalf("nil operation error=%v", err)
	}
	zero := &Gate{}
	if err := zero.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != ErrGate {
		t.Fatalf("zero gate error=%v", err)
	}
	ctx := context.WithValue(context.Background(), struct{}{}, "original context")
	if err := gate.Run(ctx, func(gotCtx context.Context, gotDevice blockdevicecontract.Device) error {
		if gotCtx != ctx || gotDevice != memory {
			t.Fatalf("identity context/device=(%p,%p), want (%p,%p)", gotCtx, gotDevice, ctx, memory)
		}
		return errOperation
	}); err != errOperation {
		t.Fatalf("callback error=%v", err)
	}
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != nil {
		t.Fatalf("permit not released after callback error: %v", err)
	}
}

func TestRunOperationAndActiveCancellationSemantics(t *testing.T) {
	memory, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 1})
	gate, err := Open(memory)
	if err != nil {
		t.Fatal(err)
	}
	canceled, cancel := context.WithCancel(context.Background())
	cancel()
	if err := gate.Run(canceled, nil); err != ErrOperation {
		t.Fatalf("nil callback must precede canceled-context check, got %v", err)
	}
	if err := gate.Run(canceled, func(context.Context, blockdevicecontract.Device) error {
		t.Fatal("callback ran with context canceled before permit acquisition")
		return nil
	}); err != context.Canceled {
		t.Fatalf("pre-canceled context error=%v", err)
	}
	running, stop := context.WithCancel(context.Background())
	called := false
	if err := gate.Run(running, func(ctx context.Context, device blockdevicecontract.Device) error {
		called = true
		if ctx != running || device != memory {
			t.Fatal("callback did not receive original context and device")
		}
		stop()
		return nil
	}); err != nil || !called {
		t.Fatalf("running callback result should govern cancellation: called=%v err=%v", called, err)
	}
}

func TestRunReleasesPermitDuringPanicUnwind(t *testing.T) {
	memory, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 1})
	gate, _ := Open(memory)
	func() {
		defer func() {
			if recover() != "test panic" {
				t.Fatal("callback panic was not preserved")
			}
		}()
		_ = gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { panic("test panic") })
	}()
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != nil {
		t.Fatalf("permit not released after panic: %v", err)
	}
}

func TestRunCancellationWhileWaitingReturnsExactError(t *testing.T) {
	memory, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 1})
	gate, _ := Open(memory)
	holding := make(chan struct{})
	entered := make(chan struct{})
	holderDone := make(chan error, 1)
	go func() {
		holderDone <- gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error {
			close(entered)
			<-holding
			return nil
		})
	}()
	select {
	case <-entered:
	case <-time.After(5 * time.Second):
		close(holding)
		<-holderDone
		t.Fatal("exclusive callback did not enter")
	}
	base, cancel := context.WithCancel(context.Background())
	waiterCtx := &signalingWaitContext{Context: base, waiting: make(chan struct{})}
	var calls atomic.Int32
	waiterDone := make(chan error, 1)
	go func() {
		waiterDone <- gate.Run(waiterCtx, func(context.Context, blockdevicecontract.Device) error { calls.Add(1); return nil })
	}()
	select {
	case <-waiterCtx.waiting:
	case err := <-waiterDone:
		close(holding)
		<-holderDone
		t.Fatalf("waiter returned before cancellation while permit was held: %v", err)
	case <-time.After(2 * time.Second):
		close(holding)
		<-holderDone
		<-waiterDone
		t.Fatal("waiter did not reach its cancelable permit wait")
	}
	cancel()
	select {
	case err := <-waiterDone:
		if err != context.Canceled || calls.Load() != 0 {
			close(holding)
			<-holderDone
			t.Fatalf("waiting cancellation err=%v calls=%d", err, calls.Load())
		}
	case <-time.After(2 * time.Second):
		close(holding)
		<-holderDone
		<-waiterDone
		t.Fatal("canceled waiter did not leave the permit wait")
	}
	close(holding)
	if err := await(t, holderDone); err != nil {
		t.Fatal(err)
	}
}

func TestRunHoldsOneExclusiveInterval(t *testing.T) {
	memory, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 1})
	gate, _ := Open(memory)
	firstEntered := make(chan struct{})
	firstRelease := make(chan struct{})
	firstDone := make(chan error, 1)
	go func() {
		firstDone <- gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error {
			close(firstEntered)
			<-firstRelease
			return nil
		})
	}()
	select {
	case <-firstEntered:
	case <-time.After(5 * time.Second):
		close(firstRelease)
		<-firstDone
		t.Fatal("first operation did not enter")
	}
	waitCtx := &signalingWaitContext{Context: context.Background(), waiting: make(chan struct{})}
	secondEntered := make(chan struct{})
	secondDone := make(chan error, 1)
	go func() {
		secondDone <- gate.Run(waitCtx, func(context.Context, blockdevicecontract.Device) error {
			close(secondEntered)
			return nil
		})
	}()
	select {
	case <-waitCtx.waiting:
	case <-secondEntered:
		close(firstRelease)
		<-firstDone
		<-secondDone
		t.Fatal("second operation overlapped the held exclusive interval")
	case err := <-secondDone:
		close(firstRelease)
		<-firstDone
		t.Fatalf("second operation returned before first release: %v", err)
	case <-time.After(5 * time.Second):
		close(firstRelease)
		<-firstDone
		<-secondDone
		t.Fatal("second operation did not reach permit wait")
	}
	close(firstRelease)
	if err := await(t, firstDone); err != nil {
		t.Fatal(err)
	}
	if err := await(t, secondDone); err != nil {
		t.Fatal(err)
	}
}

func TestRunRechecksContextAfterAcquiringPermit(t *testing.T) {
	memory, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 1})
	gate, _ := Open(memory)
	ctx := &canceledAfterPermitContext{done: make(chan struct{})}
	var calls atomic.Int32
	if err := gate.Run(ctx, func(context.Context, blockdevicecontract.Device) error { calls.Add(1); return nil }); err != context.Canceled || calls.Load() != 0 {
		t.Fatalf("post-acquire cancellation err=%v calls=%d", err, calls.Load())
	}
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != nil {
		t.Fatalf("canceled acquisition did not return permit: %v", err)
	}
}

func TestRunUsesIndependentGatesForDifferentDevices(t *testing.T) {
	firstMemory, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 1})
	secondMemory, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 1})
	first, _ := Open(firstMemory)
	second, _ := Open(secondMemory)
	entered := make(chan struct{})
	release := make(chan struct{})
	firstDone := make(chan error, 1)
	go func() {
		firstDone <- first.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error {
			close(entered)
			<-release
			return nil
		})
	}()
	select {
	case <-entered:
	case <-time.After(5 * time.Second):
		close(release)
		<-firstDone
		t.Fatal("first gate did not enter")
	}
	secondDone := make(chan error, 1)
	go func() {
		secondDone <- second.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
			if device != secondMemory {
				return errors.New("wrong second device")
			}
			return nil
		})
	}()
	select {
	case err := <-secondDone:
		if err != nil {
			close(release)
			<-firstDone
			t.Fatal(err)
		}
	case <-time.After(5 * time.Second):
		close(release)
		<-firstDone
		t.Fatal("independent device gate was blocked by another device")
	}
	close(release)
	if err := await(t, firstDone); err != nil {
		t.Fatal(err)
	}
}

func TestParallelWorkersPreserveWholePageReadModifyWriteAcrossRestart(t *testing.T) {
	const workerCount = 8
	const incrementsPerWorker = 32
	underlying, err := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 8, BytesPerBlock: 8})
	if err != nil {
		t.Fatal(err)
	}
	device := &countedDevice{inner: underlying}
	gate, err := Open(device)
	if err != nil {
		t.Fatal(err)
	}
	layout := storagepagelayout.Layout{Geometry: device.Geometry(), FirstBlock: 2, PageCount: 1, BlocksPerPage: 2}
	workers := make([]storageparallelworkers.Worker, workerCount)
	for i := range workers {
		workers[i] = func(ctx context.Context) error {
			return gate.Run(ctx, func(_ context.Context, held blockdevicecontract.Device) error {
				pager, err := storagepageio.Open(held, layout)
				if err != nil {
					return err
				}
				for range incrementsPerWorker {
					page, err := pager.ReadPage(0)
					if err != nil {
						return err
					}
					value := binary.LittleEndian.Uint64(page[:8])
					binary.LittleEndian.PutUint64(page[:8], value+1)
					if _, err := pager.WritePage(0, page); err != nil {
						return err
					}
					if err := pager.Flush(); err != nil {
						return err
					}
				}
				return nil
			})
		}
	}
	report, err := storageparallelworkers.Execute(context.Background(), workers)
	if err != nil || len(report.Outcomes) != workerCount {
		t.Fatalf("worker report/error=(%+v,%v)", report, err)
	}
	for i, outcome := range report.Outcomes {
		if outcome != nil {
			t.Fatalf("worker %d outcome=%v", i, outcome)
		}
	}
	if device.reads.Load() != workerCount*incrementsPerWorker*2 || device.writes.Load() != workerCount*incrementsPerWorker*2 || device.flushes.Load() != workerCount*incrementsPerWorker {
		t.Fatalf("page I/O counts reads/writes/flushes=%d/%d/%d", device.reads.Load(), device.writes.Load(), device.flushes.Load())
	}
	restarted, err := underlying.Restart()
	if err != nil {
		t.Fatal(err)
	}
	pager, err := storagepageio.Open(restarted, layout)
	if err != nil {
		t.Fatal(err)
	}
	page, err := pager.ReadPage(0)
	if err != nil {
		t.Fatal(err)
	}
	if got, want := binary.LittleEndian.Uint64(page[:8]), uint64(workerCount*incrementsPerWorker); got != want {
		t.Fatalf("durable counter=%d, want %d", got, want)
	}
	for _, value := range page[8:] {
		if value != 0 {
			t.Fatalf("unexpected page byte after counter update: %x", page)
		}
	}
}

func TestHDDParallelReadModifyWriteIsAtomicAcrossRestart(t *testing.T) {
	const workerCount = 16
	const incrementsPerWorker = 12
	underlying := hddblockdevice.New()
	gate, err := Open(underlying)
	if err != nil {
		t.Fatal(err)
	}
	layout := storagepagelayout.Layout{Geometry: underlying.Geometry(), FirstBlock: 2, PageCount: 1, BlocksPerPage: 2}
	workers := make([]storageparallelworkers.Worker, workerCount)
	for i := range workers {
		workers[i] = func(ctx context.Context) error {
			return gate.Run(ctx, func(_ context.Context, held blockdevicecontract.Device) error {
				pager, err := storagepageio.Open(held, layout)
				if err != nil {
					return err
				}
				for range incrementsPerWorker {
					page, err := pager.ReadPage(0)
					if err != nil {
						return err
					}
					value := binary.LittleEndian.Uint64(page[:8])
					binary.LittleEndian.PutUint64(page[:8], value+1)
					if _, err := pager.WritePage(0, page); err != nil {
						return err
					}
					if err := pager.Flush(); err != nil {
						return err
					}
				}
				return nil
			})
		}
	}
	report, err := storageparallelworkers.Execute(context.Background(), workers)
	if err != nil || len(report.Outcomes) != workerCount {
		t.Fatalf("worker report/error=(%+v,%v)", report, err)
	}
	for index, outcome := range report.Outcomes {
		if outcome != nil {
			t.Fatalf("worker %d outcome=%v", index, outcome)
		}
	}
	restarted, err := underlying.Restart()
	if err != nil {
		t.Fatal(err)
	}
	restartedGate, err := Open(restarted)
	if err != nil {
		t.Fatal(err)
	}
	var persisted []byte
	if err := restartedGate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
		pager, err := storagepageio.Open(device, layout)
		if err != nil {
			return err
		}
		persisted, err = pager.ReadPage(0)
		return err
	}); err != nil {
		t.Fatal(err)
	}
	if got, want := binary.LittleEndian.Uint64(persisted[:8]), uint64(workerCount*incrementsPerWorker); got != want {
		t.Fatalf("durable HDD counter=%d, want %d", got, want)
	}
	for _, value := range persisted[8:] {
		if value != 0 {
			t.Fatalf("unexpected HDD page byte after counter update: %x", persisted)
		}
	}
}

func FuzzExclusivePageCounter(f *testing.F) {
	f.Add(uint8(3), uint8(2))
	f.Add(uint8(8), uint8(4))
	f.Fuzz(func(t *testing.T, workersRaw, incrementsRaw uint8) {
		workersCount := int(workersRaw%8) + 1
		increments := int(incrementsRaw%5) + 1
		underlying, err := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 8})
		if err != nil {
			t.Fatal(err)
		}
		gate, err := Open(underlying)
		if err != nil {
			t.Fatal(err)
		}
		layout := storagepagelayout.Layout{Geometry: underlying.Geometry(), PageCount: 1, BlocksPerPage: 1}
		workers := make([]storageparallelworkers.Worker, workersCount)
		for i := range workers {
			workers[i] = func(ctx context.Context) error {
				return gate.Run(ctx, func(_ context.Context, device blockdevicecontract.Device) error {
					pager, err := storagepageio.Open(device, layout)
					if err != nil {
						return err
					}
					for range increments {
						page, err := pager.ReadPage(0)
						if err != nil {
							return err
						}
						binary.LittleEndian.PutUint64(page, binary.LittleEndian.Uint64(page)+1)
						if _, err := pager.WritePage(0, page); err != nil {
							return err
						}
						if err := pager.Flush(); err != nil {
							return err
						}
					}
					return nil
				})
			}
		}
		report, err := storageparallelworkers.Execute(context.Background(), workers)
		if err != nil {
			t.Fatal(err)
		}
		for _, outcome := range report.Outcomes {
			if outcome != nil {
				t.Fatal(outcome)
			}
		}
		restarted, err := underlying.Restart()
		if err != nil {
			t.Fatal(err)
		}
		persisted, err := restarted.ReadBlock(0)
		if err != nil {
			t.Fatal(err)
		}
		if got, want := binary.LittleEndian.Uint64(persisted), uint64(workersCount*increments); got != want {
			t.Fatalf("persisted count=%d want=%d", got, want)
		}
	})
}

var errReplacement = errors.New("replacement refused")

func TestReplacePublishesFreshSameGeometryView(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 2, BytesPerBlock: 8}
	oldDevice, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	newDevice, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	if err := newDevice.WriteBlock(1, []byte{1, 2, 3, 4, 5, 6, 7, 8}); err != nil {
		t.Fatal(err)
	}
	if err := newDevice.Flush(); err != nil {
		t.Fatal(err)
	}
	gate, err := Open(oldDevice)
	if err != nil {
		t.Fatal(err)
	}
	ctx := context.WithValue(context.Background(), struct{}{}, "replacement context")
	called := false
	if err := gate.Replace(ctx, func(gotCtx context.Context, current blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		called = true
		if gotCtx != ctx || current != oldDevice {
			t.Fatalf("replacement callback identity=(%p,%p), want (%p,%p)", gotCtx, current, ctx, oldDevice)
		}
		return newDevice, nil
	}); err != nil {
		t.Fatal(err)
	}
	if !called {
		t.Fatal("replacement callback was not called")
	}
	if err := gate.Run(context.Background(), func(_ context.Context, current blockdevicecontract.Device) error {
		if current != newDevice {
			t.Fatalf("Run got stale device %p, want %p", current, newDevice)
		}
		value, err := current.ReadBlock(1)
		if err != nil {
			return err
		}
		if !reflect.DeepEqual(value, []byte{1, 2, 3, 4, 5, 6, 7, 8}) {
			t.Fatalf("replacement durable bytes=%v", value)
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
}

func TestReplaceRefusalsLeaveCurrentDevice(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 2, BytesPerBlock: 8}
	oldDevice, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	sameGeometry, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	wrongGeometry, err := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 4, BytesPerBlock: 8})
	if err != nil {
		t.Fatal(err)
	}
	gate, err := Open(oldDevice)
	if err != nil {
		t.Fatal(err)
	}
	var typedNil blockdevicecontract.Device = (*typedNilDevice)(nil)
	tests := []struct {
		name          string
		proposed      blockdevicecontract.Device
		callbackError error
		want          error
	}{
		{"callback error", sameGeometry, errReplacement, errReplacement},
		{"typed nil device", typedNil, nil, ErrDevice},
		{"invalid geometry", invalidGeometryDevice{}, nil, blockdevicecontract.ErrInvalidGeometry},
		{"different geometry", wrongGeometry, nil, ErrReplacementGeometry},
	}
	for _, test := range tests {
		t.Run(test.name, func(t *testing.T) {
			calls := 0
			err := gate.Replace(context.Background(), func(_ context.Context, current blockdevicecontract.Device) (blockdevicecontract.Device, error) {
				calls++
				if current != oldDevice {
					t.Fatalf("callback got stale input %p", current)
				}
				return test.proposed, test.callbackError
			})
			if err != test.want || calls != 1 {
				t.Fatalf("Replace err/calls=(%v,%d), want (%v,1)", err, calls, test.want)
			}
			if runErr := gate.Run(context.Background(), func(_ context.Context, current blockdevicecontract.Device) error {
				if current != oldDevice {
					t.Fatalf("failed replacement published %p, want %p", current, oldDevice)
				}
				return nil
			}); runErr != nil {
				t.Fatal(runErr)
			}
		})
	}
}

func TestReplacePanicReleasesPermitAndKeepsOriginal(t *testing.T) {
	oldDevice, err := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 8})
	if err != nil {
		t.Fatal(err)
	}
	newDevice, err := memoryblockdevice.New(oldDevice.Geometry())
	if err != nil {
		t.Fatal(err)
	}
	gate, err := Open(oldDevice)
	if err != nil {
		t.Fatal(err)
	}
	marker := errors.New("replacement panic")
	func() {
		defer func() {
			if got := recover(); got != marker {
				t.Fatalf("panic=%v, want %v", got, marker)
			}
		}()
		_ = gate.Replace(context.Background(), func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
			_ = newDevice
			panic(marker)
		})
	}()
	if err := gate.Run(context.Background(), func(_ context.Context, current blockdevicecontract.Device) error {
		if current != oldDevice {
			t.Fatalf("panic changed device binding: %p", current)
		}
		return nil
	}); err != nil {
		t.Fatalf("permit not released after replacement panic: %v", err)
	}
}

func TestReplaceValidationAndCancellationOrder(t *testing.T) {
	memory, err := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 8})
	if err != nil {
		t.Fatal(err)
	}
	gate, err := Open(memory)
	if err != nil {
		t.Fatal(err)
	}
	var typed context.Context = (*typedNilContext)(nil)
	if err := (*Gate)(nil).Replace(typed, nil); err != ErrContext {
		t.Fatalf("typed nil context error=%v", err)
	}
	if err := (*Gate)(nil).Replace(context.Background(), nil); err != ErrGate {
		t.Fatalf("nil gate error=%v", err)
	}
	if err := (&Gate{}).Replace(context.Background(), func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		return memory, nil
	}); err != ErrGate {
		t.Fatalf("zero gate error=%v", err)
	}
	if err := gate.Replace(context.Background(), nil); err != ErrOperation {
		t.Fatalf("nil callback error=%v", err)
	}
	canceled, cancel := context.WithCancel(context.Background())
	cancel()
	if err := gate.Replace(canceled, nil); err != ErrOperation {
		t.Fatalf("nil replacement callback must precede canceled-context check: %v", err)
	}
	calls := 0
	if err := gate.Replace(canceled, func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		calls++
		return memory, nil
	}); err != context.Canceled || calls != 0 {
		t.Fatalf("canceled Replace err/calls=(%v,%d)", err, calls)
	}
	postAcquire := &canceledAfterPermitContext{done: make(chan struct{})}
	if err := gate.Replace(postAcquire, func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		calls++
		return memory, nil
	}); err != context.Canceled || calls != 0 {
		t.Fatalf("post-acquire canceled Replace err/calls=(%v,%d)", err, calls)
	}
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != nil {
		t.Fatalf("canceled replacement leaked permit: %v", err)
	}
}

func TestReplaceCancellationWhileWaitingReturnsExactError(t *testing.T) {
	memory, err := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 8})
	if err != nil {
		t.Fatal(err)
	}
	gate, err := Open(memory)
	if err != nil {
		t.Fatal(err)
	}
	holding := make(chan struct{})
	holderEntered := make(chan struct{})
	holderDone := make(chan error, 1)
	go func() {
		holderDone <- gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { close(holderEntered); <-holding; return nil })
	}()
	await(t, holderEntered)
	ctx, cancel := context.WithCancel(context.Background())
	waitCtx := &signalingWaitContext{Context: ctx, waiting: make(chan struct{})}
	calls := atomic.Int32{}
	replaceDone := make(chan error, 1)
	go func() {
		replaceDone <- gate.Replace(waitCtx, func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
			calls.Add(1)
			return memory, nil
		})
	}()
	await(t, waitCtx.waiting)
	cancel()
	if err := await(t, replaceDone); err != context.Canceled || calls.Load() != 0 {
		close(holding)
		<-holderDone
		t.Fatalf("waiting Replace err/calls=(%v,%d)", err, calls.Load())
	}
	close(holding)
	if err := await(t, holderDone); err != nil {
		t.Fatal(err)
	}
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != nil {
		t.Fatalf("canceled waiter consumed permit: %v", err)
	}
}

func TestReplacePublishesBeforeNextWaitingRunEnters(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 8}
	oldDevice, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	newDevice, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	gate, err := Open(oldDevice)
	if err != nil {
		t.Fatal(err)
	}
	callbackEntered := make(chan struct{})
	allowPublish := make(chan struct{})
	replaceDone := make(chan error, 1)
	var callbackReturned atomic.Bool
	go func() {
		replaceDone <- gate.Replace(context.Background(), func(_ context.Context, current blockdevicecontract.Device) (blockdevicecontract.Device, error) {
			if current != oldDevice {
				return nil, errors.New("replacement received stale binding")
			}
			close(callbackEntered)
			<-allowPublish
			callbackReturned.Store(true)
			return newDevice, nil
		})
	}()
	await(t, callbackEntered)
	waitCtx := &signalingWaitContext{Context: context.Background(), waiting: make(chan struct{})}
	runDevice := make(chan blockdevicecontract.Device, 1)
	runDone := make(chan error, 1)
	go func() {
		runDone <- gate.Run(waitCtx, func(_ context.Context, current blockdevicecontract.Device) error {
			if !callbackReturned.Load() {
				return errors.New("Run overlapped replacement callback")
			}
			runDevice <- current
			return nil
		})
	}()
	await(t, waitCtx.waiting)
	close(allowPublish)
	if err := await(t, replaceDone); err != nil {
		t.Fatal(err)
	}
	if err := await(t, runDone); err != nil {
		t.Fatal(err)
	}
	if got := await(t, runDevice); got != newDevice {
		t.Fatalf("waiting Run got %p, want published %p", got, newDevice)
	}
}

func TestReplaceHDDUsesFreshDurableRestartView(t *testing.T) {
	original := hddblockdevice.New()
	gate, err := Open(original)
	if err != nil {
		t.Fatal(err)
	}
	want := []byte{8, 7, 6, 5, 4, 3, 2, 1}
	if err := original.WriteBlock(5, want); err != nil {
		t.Fatal(err)
	}
	if err := original.Flush(); err != nil {
		t.Fatal(err)
	}
	restarted, err := original.Restart()
	if err != nil {
		t.Fatal(err)
	}
	if err := gate.Replace(context.Background(), func(_ context.Context, current blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		if current != original {
			t.Fatalf("callback current=%p want %p", current, original)
		}
		return restarted, nil
	}); err != nil {
		t.Fatal(err)
	}
	if err := gate.Run(context.Background(), func(_ context.Context, current blockdevicecontract.Device) error {
		if current != restarted {
			t.Fatalf("Run current=%p want restarted %p", current, restarted)
		}
		got, err := current.ReadBlock(5)
		if err != nil {
			return err
		}
		if !reflect.DeepEqual(got, want) {
			t.Fatalf("restarted bytes=%v want=%v", got, want)
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
}

func FuzzReplaceDeviceBinding(f *testing.F) {
	f.Add(uint8(0))
	f.Add(uint8(1))
	f.Add(uint8(2))
	f.Add(uint8(3))
	f.Fuzz(func(t *testing.T, mode uint8) {
		geometry := blockdevicecontract.Geometry{BlockCount: 2, BytesPerBlock: 8}
		original, err := memoryblockdevice.New(geometry)
		if err != nil {
			t.Fatal(err)
		}
		replacement, err := memoryblockdevice.New(geometry)
		if err != nil {
			t.Fatal(err)
		}
		gate, err := Open(original)
		if err != nil {
			t.Fatal(err)
		}
		var proposed blockdevicecontract.Device = replacement
		var callbackErr error
		switch mode % 4 {
		case 1:
			proposed, err = memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 3, BytesPerBlock: 8})
			if err != nil {
				t.Fatal(err)
			}
		case 2:
			callbackErr = errReplacement
		case 3:
			proposed = (*typedNilDevice)(nil)
		}
		gotErr := gate.Replace(context.Background(), func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
			return proposed, callbackErr
		})
		shouldPublish := mode%4 == 0
		if shouldPublish != (gotErr == nil) {
			t.Fatalf("mode=%d got error %v", mode, gotErr)
		}
		if err := gate.Run(context.Background(), func(_ context.Context, current blockdevicecontract.Device) error {
			want := blockdevicecontract.Device(original)
			if shouldPublish {
				want = replacement
			}
			if current != want {
				t.Fatalf("mode=%d binding=%p want=%p", mode, current, want)
			}
			return nil
		}); err != nil {
			t.Fatal(err)
		}
	})
}
