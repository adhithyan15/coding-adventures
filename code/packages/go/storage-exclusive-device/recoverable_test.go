package storageexclusivedevice

import (
	"context"
	"errors"
	"reflect"
	"sync"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-block-device"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
)

var (
	errLowerWrite = errors.New("lower write failed")
	errLowerFlush = errors.New("lower flush failed")
	errRecovery   = errors.New("recovery failed")
)

func TestOpenRecoverableForwardsDeviceAdmission(t *testing.T) {
	if gate, err := OpenRecoverable(nil); err != ErrDevice || gate != nil {
		t.Fatalf("nil device=(%v,%v)", gate, err)
	}
	var typedNil blockdevicecontract.Device = (*typedNilDevice)(nil)
	if gate, err := OpenRecoverable(typedNil); err != ErrDevice || gate != nil {
		t.Fatalf("typed nil device=(%v,%v)", gate, err)
	}
	if gate, err := OpenRecoverable(invalidGeometryDevice{}); err != blockdevicecontract.ErrInvalidGeometry || gate != nil {
		t.Fatalf("invalid geometry=(%v,%v)", gate, err)
	}
}

func TestRecoverableRunValidationOrder(t *testing.T) {
	base, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 4})
	gate, _ := OpenRecoverable(base)
	var typed context.Context = (*typedNilContext)(nil)
	if err := (*RecoverableGate)(nil).Run(typed, nil); err != ErrContext {
		t.Fatalf("context precedence=%v", err)
	}
	if err := (*RecoverableGate)(nil).Run(context.Background(), nil); err != ErrGate {
		t.Fatalf("gate precedence=%v", err)
	}
	if err := gate.Run(context.Background(), nil); err != ErrOperation {
		t.Fatalf("nil callback=%v", err)
	}
	canceled, cancel := context.WithCancel(context.Background())
	cancel()
	called := false
	if err := gate.Run(canceled, func(context.Context, blockdevicecontract.Device) error { called = true; return nil }); err != context.Canceled || called {
		t.Fatalf("canceled Run err/called=(%v,%v)", err, called)
	}
}

type effectFaultDevice struct {
	blockdevicecontract.Device
	writeErr error
	flushErr error
}

func (device *effectFaultDevice) WriteBlock(id int64, data []byte) error {
	if device.writeErr != nil {
		return device.writeErr
	}
	return device.Device.WriteBlock(id, data)
}

func (device *effectFaultDevice) Flush() error {
	if device.flushErr != nil {
		return device.flushErr
	}
	return device.Device.Flush()
}

func TestRecoverableRunFencesOnlyAfterUncertainEffects(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 2, BytesPerBlock: 4}
	base, _ := memoryblockdevice.New(geometry)
	gate, err := OpenRecoverable(base)
	if err != nil {
		t.Fatal(err)
	}
	if err := gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
		if got := device.Geometry(); got != geometry {
			t.Fatalf("forwarded geometry=%+v want %+v", got, geometry)
		}
		if _, err := device.ReadBlock(0); err != nil {
			return err
		}
		return errOperation
	}); err != errOperation {
		t.Fatalf("read-only callback error=%v", err)
	}
	if err := gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
		return device.WriteBlock(0, []byte{1, 2, 3, 4})
	}); err != nil {
		t.Fatalf("successful write fenced gate: %v", err)
	}
	if err := gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
		return device.Flush()
	}); err != nil {
		t.Fatalf("successful flush fenced gate: %v", err)
	}
	if err := gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
		if device.WriteBlock(1, []byte{5, 6, 7, 8}) != nil {
			return errors.New("unexpected lower write error")
		}
		return errOperation
	}); err != errOperation {
		t.Fatalf("effect callback error=%v", err)
	}
	called := false
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { called = true; return nil }); err != ErrRecoveryRequired || called {
		t.Fatalf("fenced Run err/called=(%v,%v)", err, called)
	}
}

func TestRecoverableValidationOrderAndCanceledWaiter(t *testing.T) {
	base, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 4})
	gate, _ := OpenRecoverable(base)
	var typed context.Context = (*typedNilContext)(nil)
	if err := (*RecoverableGate)(nil).Recover(typed, nil, nil); err != ErrContext {
		t.Fatalf("context precedence=%v", err)
	}
	if err := (*RecoverableGate)(nil).Recover(context.Background(), nil, nil); err != ErrGate {
		t.Fatalf("gate precedence=%v", err)
	}
	if err := gate.Recover(context.Background(), nil, nil); err != ErrOperation {
		t.Fatalf("callback precedence=%v", err)
	}
	if err := gate.Recover(context.Background(), func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		return base, nil
	}, nil); err != ErrOperation {
		t.Fatalf("recovery callback validation=%v", err)
	}
	canceled, cancel := context.WithCancel(context.Background())
	cancel()
	called := false
	if err := gate.Recover(canceled, func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		called = true
		return base, nil
	}, func(context.Context, blockdevicecontract.Device) error { called = true; return nil }); err != context.Canceled || called {
		t.Fatalf("canceled recovery err/called=(%v,%v)", err, called)
	}
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != nil {
		t.Fatalf("canceled recovery did not return permit: %v", err)
	}
}

func TestRecoverableRunReportsSwallowedFirstEffectError(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 4}
	base, _ := memoryblockdevice.New(geometry)
	device := &effectFaultDevice{Device: base, writeErr: errLowerWrite, flushErr: errLowerFlush}
	gate, err := OpenRecoverable(device)
	if err != nil {
		t.Fatal(err)
	}
	if err := gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		if err := held.WriteBlock(0, []byte{1, 2, 3, 4}); err != errLowerWrite {
			t.Fatalf("write error identity=%v", err)
		}
		if err := held.Flush(); err != errLowerFlush {
			t.Fatalf("flush error identity=%v", err)
		}
		return nil
	}); err != errLowerWrite {
		t.Fatalf("swallowed effect failure=%v, want first lower write error", err)
	}
	called := false
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { called = true; return nil }); err != ErrRecoveryRequired || called {
		t.Fatalf("effect error did not fence: err/called=(%v,%v)", err, called)
	}
	callbackErr := errors.New("callback error wins")
	otherBase, _ := memoryblockdevice.New(geometry)
	other := &effectFaultDevice{Device: otherBase, writeErr: errLowerWrite}
	otherGate, _ := OpenRecoverable(other)
	if err := otherGate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
		_ = device.WriteBlock(0, []byte{4, 3, 2, 1})
		return callbackErr
	}); err != callbackErr {
		t.Fatalf("callback error did not retain precedence: %v", err)
	}
}

func TestRecoverableRunPanicAfterEffectFencesAndReleasesPermit(t *testing.T) {
	base, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 4})
	gate, _ := OpenRecoverable(base)
	func() {
		defer func() {
			if recover() != "after write" {
				t.Fatal("operation panic was not preserved")
			}
		}()
		_ = gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
			if err := device.WriteBlock(0, []byte{1, 2, 3, 4}); err != nil {
				return err
			}
			panic("after write")
		})
	}()
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != ErrRecoveryRequired {
		t.Fatalf("panic did not leave gate fenced: %v", err)
	}
}

func TestRecoverableRecoverPreservesBindingUntilSuccess(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 2, BytesPerBlock: 4}
	oldDevice, _ := memoryblockdevice.New(geometry)
	newDevice, _ := memoryblockdevice.New(geometry)
	wrongGeometry, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 3, BytesPerBlock: 4})
	gate, _ := OpenRecoverable(oldDevice)
	if err := gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
		if err := device.WriteBlock(0, []byte{1, 1, 1, 1}); err != nil {
			return err
		}
		return errOperation
	}); err != errOperation {
		t.Fatalf("uncertain operation error=%v", err)
	}
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != ErrRecoveryRequired {
		t.Fatal(err)
	}

	var typedNil blockdevicecontract.Device = (*typedNilDevice)(nil)
	for _, test := range []struct {
		name       string
		proposed   blockdevicecontract.Device
		restartErr error
		want       error
	}{
		{"restart error", newDevice, errReplacement, errReplacement},
		{"typed nil", typedNil, nil, ErrDevice},
		{"invalid geometry", invalidGeometryDevice{}, nil, blockdevicecontract.ErrInvalidGeometry},
		{"different geometry", wrongGeometry, nil, ErrReplacementGeometry},
	} {
		t.Run(test.name, func(t *testing.T) {
			recoveryCalls := 0
			err := gate.Recover(context.Background(), func(_ context.Context, current blockdevicecontract.Device) (blockdevicecontract.Device, error) {
				if current != oldDevice {
					t.Fatalf("restart got %p, want old %p", current, oldDevice)
				}
				return test.proposed, test.restartErr
			}, func(context.Context, blockdevicecontract.Device) error { recoveryCalls++; return nil })
			if err != test.want || recoveryCalls != 0 {
				t.Fatalf("Recover err/calls=(%v,%d), want (%v,0)", err, recoveryCalls, test.want)
			}
			if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error {
				t.Fatal("fenced gate admitted callback")
				return nil
			}); err != ErrRecoveryRequired {
				t.Fatalf("gate lost fence: %v", err)
			}
		})
	}

	var gotCtx context.Context
	if err := gate.Recover(context.Background(), func(_ context.Context, current blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		if current != oldDevice {
			t.Fatalf("restart current identity=%p", current)
		}
		return newDevice, nil
	}, func(ctx context.Context, candidate blockdevicecontract.Device) error {
		gotCtx = ctx
		if candidate != newDevice {
			t.Fatalf("recovery candidate=%p, want %p", candidate, newDevice)
		}
		if err := candidate.WriteBlock(1, []byte{9, 8, 7, 6}); err != nil {
			return err
		}
		return candidate.Flush()
	}); err != nil {
		t.Fatal(err)
	}
	if gotCtx == nil {
		t.Fatal("recovery did not receive context")
	}
	if err := gate.Run(context.Background(), func(_ context.Context, current blockdevicecontract.Device) error {
		if !sameBoundDevice(current, newDevice) {
			t.Fatalf("published binding=%p, want %p", current, newDevice)
		}
		got, err := current.ReadBlock(1)
		if err != nil {
			return err
		}
		if !reflect.DeepEqual(got, []byte{9, 8, 7, 6}) {
			t.Fatalf("recovered bytes=%v", got)
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
}

func TestRecoverableShapeRefusalPreservesInitiallyReadyState(t *testing.T) {
	oldDevice, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 2, BytesPerBlock: 4})
	wrong, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 3, BytesPerBlock: 4})
	gate, _ := OpenRecoverable(oldDevice)
	called := false
	err := gate.Recover(context.Background(), func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		return wrong, nil
	}, func(context.Context, blockdevicecontract.Device) error { called = true; return nil })
	if err != ErrReplacementGeometry || called {
		t.Fatalf("shape refusal err/called=(%v,%v)", err, called)
	}
	if err := gate.Run(context.Background(), func(_ context.Context, view blockdevicecontract.Device) error {
		if !sameBoundDevice(view, oldDevice) {
			t.Fatal("shape refusal replaced binding")
		}
		return nil
	}); err != nil {
		t.Fatalf("shape refusal changed ready state: %v", err)
	}
}

func TestRecoverablePanicDuringRecoveryRemainsFencedAndReleasesPermit(t *testing.T) {
	oldDevice, _ := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 4})
	newDevice, _ := memoryblockdevice.New(oldDevice.Geometry())
	gate, _ := OpenRecoverable(oldDevice)
	func() {
		defer func() {
			if recover() != "recovery panic" {
				t.Fatal("recovery panic was not preserved")
			}
		}()
		_ = gate.Recover(context.Background(), func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
			return newDevice, nil
		}, func(context.Context, blockdevicecontract.Device) error { panic("recovery panic") })
	}()
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { t.Fatal("panic unblocked gate"); return nil }); err != ErrRecoveryRequired {
		t.Fatalf("recovery panic lost fence: %v", err)
	}
	if err := gate.Recover(context.Background(), func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		return newDevice, nil
	}, func(context.Context, blockdevicecontract.Device) error { return nil }); err != nil {
		t.Fatalf("permit not released after panic: %v", err)
	}
}

func TestRecoverableKeepsPermitThroughRestartAndRecovery(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 4}
	oldDevice, _ := memoryblockdevice.New(geometry)
	newDevice, _ := memoryblockdevice.New(geometry)
	gate, _ := OpenRecoverable(oldDevice)
	if err := gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
		return device.WriteBlock(0, []byte{1, 2, 3, 4})
	}); err != nil {
		t.Fatal(err)
	}
	if err := gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
		if err := device.WriteBlock(0, []byte{1, 2, 3, 4}); err != nil {
			return err
		}
		return errOperation
	}); err != errOperation {
		t.Fatal(err)
	}
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != ErrRecoveryRequired {
		t.Fatal("uncertain operation did not fence")
	}
	entered, continueRecovery := make(chan struct{}), make(chan struct{})
	recoveryDone := make(chan error, 1)
	go func() {
		recoveryDone <- gate.Recover(context.Background(), func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
			return newDevice, nil
		}, func(context.Context, blockdevicecontract.Device) error {
			close(entered)
			<-continueRecovery
			return nil
		})
	}()
	await(t, entered)
	waitCtx := &signalingWaitContext{Context: context.Background(), waiting: make(chan struct{})}
	foregroundEntered := make(chan struct{})
	foregroundDone := make(chan error, 1)
	go func() {
		foregroundDone <- gate.Run(waitCtx, func(_ context.Context, view blockdevicecontract.Device) error {
			if !sameBoundDevice(view, newDevice) {
				t.Error("foreground did not see recovered binding")
			}
			close(foregroundEntered)
			return nil
		})
	}()
	await(t, waitCtx.waiting)
	select {
	case <-foregroundEntered:
		t.Fatal("foreground overlapped recovery")
	default:
	}
	close(continueRecovery)
	if err := await(t, recoveryDone); err != nil {
		t.Fatal(err)
	}
	if err := await(t, foregroundDone); err != nil {
		t.Fatal(err)
	}
}

func TestRecoverableFailedRecoveryRemainsFencedAndCanRetry(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 4}
	oldDevice, _ := memoryblockdevice.New(geometry)
	first, _ := memoryblockdevice.New(geometry)
	second, _ := memoryblockdevice.New(geometry)
	gate, _ := OpenRecoverable(oldDevice)
	if err := gate.Run(context.Background(), func(_ context.Context, d blockdevicecontract.Device) error {
		return d.WriteBlock(0, []byte{1, 2, 3, 4})
	}); err != nil {
		t.Fatal(err)
	}
	if err := gate.Recover(context.Background(), func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		return first, nil
	}, func(context.Context, blockdevicecontract.Device) error { return errRecovery }); err != errRecovery {
		t.Fatalf("recovery err=%v", err)
	}
	if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error {
		t.Fatal("failed recovery admitted work")
		return nil
	}); err != ErrRecoveryRequired {
		t.Fatalf("failure lost fence: %v", err)
	}
	if err := gate.Recover(context.Background(), func(_ context.Context, current blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		if current != oldDevice {
			t.Fatalf("failed candidate was prematurely published: %p", current)
		}
		return second, nil
	}, func(context.Context, blockdevicecontract.Device) error { return nil }); err != nil {
		t.Fatal(err)
	}
	if err := gate.Run(context.Background(), func(_ context.Context, current blockdevicecontract.Device) error {
		if !sameBoundDevice(current, second) {
			t.Fatal("retry did not publish second device")
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
}

func sameBoundDevice(view blockdevicecontract.Device, want blockdevicecontract.Device) bool {
	tracked, ok := view.(*effectTrackingDevice)
	return ok && tracked.inner == want
}

func TestRecoverableRunWaiterAfterRealHDDWriteFailure(t *testing.T) {
	const firstBlock int64 = 6
	old := hddblockdevice.New()
	if err := old.WriteBlock(firstBlock, []byte("old-data")); err != nil {
		t.Fatal(err)
	}
	if err := old.WriteBlock(firstBlock+1, []byte("old-data")); err != nil {
		t.Fatal(err)
	}
	if err := old.Flush(); err != nil {
		t.Fatal(err)
	}
	failing := &failSecondBlockWrite{HDD: old, failBlock: firstBlock + 1}
	gate, err := OpenRecoverable(failing)
	if err != nil {
		t.Fatal(err)
	}
	writeRelease := make(chan struct{})
	writeEntered := make(chan struct{})
	operationDone := make(chan error, 1)
	go func() {
		operationDone <- gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
			if err := held.WriteBlock(firstBlock, []byte("new-data")); err != nil {
				return err
			}
			close(writeEntered)
			<-writeRelease
			if err := held.WriteBlock(firstBlock+1, []byte("new-data")); err != nil {
				return nil // The gate must surface a swallowed lower effect error.
			}
			return nil
		})
	}()
	await(t, writeEntered)
	waitCtx := &signalingWaitContext{Context: context.Background(), waiting: make(chan struct{})}
	readerCalled := make(chan struct{}, 1)
	readerDone := make(chan error, 1)
	go func() {
		readerDone <- gate.Run(waitCtx, func(_ context.Context, device blockdevicecontract.Device) error {
			readerCalled <- struct{}{}
			_, err := device.ReadBlock(firstBlock)
			return err
		})
	}()
	await(t, waitCtx.waiting)
	close(writeRelease)
	if err := await(t, operationDone); err == nil {
		t.Fatal("swallowed failed write returned nil")
	}
	if err := await(t, readerDone); err != ErrRecoveryRequired {
		t.Fatalf("waiting reader result=%v", err)
	}
	select {
	case <-readerCalled:
		t.Fatal("waiting reader entered callback before recovery")
	default:
	}

	var recovered *hddblockdevice.HDD
	if err := gate.Recover(context.Background(), func(_ context.Context, current blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		if current != failing {
			t.Fatalf("restart factory did not receive exact bound view %p", current)
		}
		var err error
		recovered, err = old.Restart()
		return recovered, err
	}, func(_ context.Context, device blockdevicecontract.Device) error {
		for _, block := range []int64{firstBlock, firstBlock + 1} {
			if err := device.WriteBlock(block, []byte("new-data")); err != nil {
				return err
			}
		}
		return device.Flush()
	}); err != nil {
		t.Fatal(err)
	}
	if err := gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
		for _, block := range []int64{firstBlock, firstBlock + 1} {
			got, err := device.ReadBlock(block)
			if err != nil {
				return err
			}
			if string(got) != "new-data" {
				t.Fatalf("recovered block %d=%q", block, got)
			}
		}
		return nil
	}); err != nil {
		t.Fatal(err)
	}
}

type failSecondBlockWrite struct {
	*hddblockdevice.HDD
	failBlock int64
	mu        sync.Mutex
	failed    bool
}

func (device *failSecondBlockWrite) WriteBlock(block int64, bytes []byte) error {
	device.mu.Lock()
	if block == device.failBlock && !device.failed {
		device.failed = true
		device.mu.Unlock()
		return errLowerWrite
	}
	device.mu.Unlock()
	return device.HDD.WriteBlock(block, bytes)
}

func FuzzRecoverableGateEffects(f *testing.F) {
	f.Add(uint8(0), []byte{1, 2, 3, 4})
	f.Add(uint8(1), []byte{9, 8, 7, 6})
	f.Add(uint8(2), []byte{0, 0, 0, 0})
	f.Fuzz(func(t *testing.T, mode uint8, data []byte) {
		payload := make([]byte, 4)
		copy(payload, data)
		base, err := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 1, BytesPerBlock: 4})
		if err != nil {
			t.Fatal(err)
		}
		gate, err := OpenRecoverable(base)
		if err != nil {
			t.Fatal(err)
		}
		switch mode % 3 {
		case 0:
			err = gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
				if _, err := device.ReadBlock(0); err != nil {
					return err
				}
				return errOperation
			})
			if err != errOperation {
				t.Fatalf("read-only error=%v", err)
			}
			if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != nil {
				t.Fatalf("read-only failure fenced gate: %v", err)
			}
		case 1:
			err = gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error { return device.WriteBlock(0, payload) })
			if err != nil {
				t.Fatal(err)
			}
			if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != nil {
				t.Fatalf("successful write fenced gate: %v", err)
			}
		case 2:
			err = gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
				if err := device.WriteBlock(0, payload); err != nil {
					return err
				}
				return errOperation
			})
			if err != errOperation {
				t.Fatalf("write then refusal=%v", err)
			}
			if err := gate.Run(context.Background(), func(context.Context, blockdevicecontract.Device) error { return nil }); err != ErrRecoveryRequired {
				t.Fatalf("uncertain write did not fence: %v", err)
			}
			fresh, err := base.Restart()
			if err != nil {
				t.Fatal(err)
			}
			if err := gate.Recover(context.Background(), func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
				return fresh, nil
			}, func(context.Context, blockdevicecontract.Device) error { return nil }); err != nil {
				t.Fatal(err)
			}
		}
	})
}
