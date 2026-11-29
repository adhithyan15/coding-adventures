package storagewalfrontiersession

import (
	"bytes"
	"context"
	"errors"
	"reflect"
	"sync"
	"testing"
	"time"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storageexclusive "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exclusive-device"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalfrontiercommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-commit"
	storagewalfrontierepochadvance "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-epoch-advance"
	storagewalfrontierrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-record"
	storagewalfrontierrecovery "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-frontier-recovery"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
)

var errDataWrite = errors.New("injected data page write failure")

func testLayouts() Layouts {
	geometry := blockdevicecontract.Geometry{BlockCount: 256, BytesPerBlock: 8}
	return Layouts{
		Log:        storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 8, BlocksPerPage: 24},
		Data:       storagepagelayout.Layout{Geometry: geometry, FirstBlock: 192, PageCount: 1, BlocksPerPage: 16},
		Checkpoint: storagepagelayout.Layout{Geometry: geometry, FirstBlock: 208, PageCount: 2, BlocksPerPage: 5},
		Frontier:   storagepagelayout.Layout{Geometry: geometry, FirstBlock: 218, PageCount: 4, BlocksPerPage: 6},
	}
}

func readyDevice(t *testing.T, layouts Layouts) *memoryblockdevice.Memory {
	t.Helper()
	device, err := memoryblockdevice.New(layouts.Log.Geometry)
	if err != nil {
		t.Fatal(err)
	}
	checkpoint := storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1}
	checkpointPage, err := storagewalcheckpointslot.Stage(checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	checkpointBytes := make([]byte, int(layouts.Checkpoint.BlocksPerPage*layouts.Checkpoint.Geometry.BytesPerBlock))
	copy(checkpointBytes, checkpointPage)
	checkpointBytes[storagewalcheckpointslot.GuardOffset] = 0
	checkpointPager, err := storagepageio.Open(device, layouts.Checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	for slot := int64(0); slot < layouts.Checkpoint.PageCount; slot++ {
		if _, err := checkpointPager.WritePage(slot, checkpointBytes); err != nil {
			t.Fatal(err)
		}
	}
	frontierFrame, err := storagewalfrontierrecord.Encode(storagewalfrontierrecord.Record{Epoch: 1, Generation: 1})
	if err != nil {
		t.Fatal(err)
	}
	frontierPage := make([]byte, int(layouts.Frontier.BlocksPerPage*layouts.Frontier.Geometry.BytesPerBlock))
	copy(frontierPage, frontierFrame)
	frontierPager, err := storagepageio.Open(device, layouts.Frontier)
	if err != nil {
		t.Fatal(err)
	}
	for slot := int64(0); slot < layouts.Frontier.PageCount; slot++ {
		if _, err := frontierPager.WritePage(slot, frontierPage); err != nil {
			t.Fatal(err)
		}
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
	return device
}

func waitFor[T any](t *testing.T, channel <-chan T) T {
	t.Helper()
	select {
	case value := <-channel:
		return value
	case <-time.After(5 * time.Second):
		t.Fatal("timed out waiting for session event")
		var zero T
		return zero
	}
}

type failDataDevice struct {
	blockdevicecontract.Device
	dataStart int64
	mu        sync.Mutex
	failed    bool
	entered   chan struct{}
	release   chan struct{}
}

func (device *failDataDevice) WriteBlock(block int64, data []byte) error {
	device.mu.Lock()
	if block == device.dataStart && !device.failed {
		device.failed = true
		entered, release := device.entered, device.release
		device.mu.Unlock()
		if entered != nil {
			close(entered)
		}
		if release != nil {
			<-release
		}
		return errDataWrite
	}
	device.mu.Unlock()
	return device.Device.WriteBlock(block, data)
}

type blockingReadDevice struct {
	blockdevicecontract.Device
	once    sync.Once
	started chan struct{}
	resume  chan struct{}
}

func (device *blockingReadDevice) ReadBlock(block int64) ([]byte, error) {
	device.once.Do(func() {
		close(device.started)
		<-device.resume
	})
	return device.Device.ReadBlock(block)
}

type waitSignalContext struct {
	context.Context
	waiting chan struct{}
	once    sync.Once
}

func (ctx *waitSignalContext) Done() <-chan struct{} {
	ctx.once.Do(func() { close(ctx.waiting) })
	return ctx.Context.Done()
}

func TestZeroSessionReturnsTypedErrorAndOpenPreservesRefusal(t *testing.T) {
	var session *Session
	if page, err := session.ReadPage(context.Background(), 0); page != nil || err != ErrSession {
		t.Fatalf("nil ReadPage=(%v,%v)", page, err)
	}
	if result, err := session.Commit(context.Background(), 1, 1, nil); !reflect.DeepEqual(result, storagewalfrontiercommit.Result{}) || err != ErrSession {
		t.Fatalf("nil Commit=(%+v,%v)", result, err)
	}
	if report, err := session.Advance(context.Background(), 2); !reflect.DeepEqual(report, storagewalfrontierepochadvance.Report{}) || err != ErrSession {
		t.Fatalf("nil Advance=(%+v,%v)", report, err)
	}
	if report, err := session.Recover(context.Background(), nil); !reflect.DeepEqual(report, storagewalfrontierrecovery.Report{}) || err != ErrSession {
		t.Fatalf("nil Recover=(%+v,%v)", report, err)
	}
	layouts := testLayouts()
	blank, _ := memoryblockdevice.New(layouts.Log.Geometry)
	opened, report, err := Open(context.Background(), blank, layouts)
	if opened != nil || err == nil || !reflect.DeepEqual(report, storagewalfrontierrecovery.Report{}) {
		t.Fatalf("blank Open=(%v,%+v,%v)", opened, report, err)
	}
}

func TestSessionOpenReadCommitAdvanceAndEpochReuse(t *testing.T) {
	layouts := testLayouts()
	device := readyDevice(t, layouts)
	session, report, err := Open(context.Background(), device, layouts)
	if err != nil || session == nil || !report.Ready {
		t.Fatalf("Open=(%v,%+v,%v)", session, report, err)
	}
	page, err := session.ReadPage(context.Background(), 0)
	if err != nil || len(page) != int(layouts.Data.BlocksPerPage*layouts.Data.Geometry.BytesPerBlock) {
		t.Fatalf("ReadPage len/err=(%d,%v)", len(page), err)
	}
	page[0] = 0xff
	pageAgain, err := session.ReadPage(context.Background(), 0)
	if err != nil || pageAgain[0] != 0 {
		t.Fatalf("read result was aliased: %x err=%v", pageAgain[0], err)
	}

	want := bytes.Repeat([]byte{0x51}, len(pageAgain))
	commit, err := session.Commit(context.Background(), 1, 41, []storagewalpreparecommit.PageImage{{PageID: 0, Image: want}})
	if err != nil || !commit.Applied || !commit.Frontier.Published || len(commit.Log.Committed) != 3 {
		t.Fatalf("Commit=(%+v,%v)", commit, err)
	}
	got, err := session.ReadPage(context.Background(), 0)
	if err != nil || !bytes.Equal(got, want) {
		t.Fatalf("read committed page equal=%v err=%v", bytes.Equal(got, want), err)
	}
	advance, err := session.Advance(context.Background(), 2)
	if err != nil || !advance.Ready.Confirmed {
		t.Fatalf("Advance=(%+v,%v)", advance, err)
	}
	got, err = session.ReadPage(context.Background(), 0)
	if err != nil || !bytes.Equal(got, want) {
		t.Fatalf("page changed across epoch advance equal=%v err=%v", bytes.Equal(got, want), err)
	}
	newWant := bytes.Repeat([]byte{0xA6}, len(want))
	commit, err = session.Commit(context.Background(), 2, 42, []storagewalpreparecommit.PageImage{{PageID: 0, Image: newWant}})
	if err != nil || !commit.Applied {
		t.Fatalf("epoch reuse Commit=(%+v,%v)", commit, err)
	}
	got, err = session.ReadPage(context.Background(), 0)
	if err != nil || !bytes.Equal(got, newWant) {
		t.Fatalf("epoch reuse page equal=%v err=%v", bytes.Equal(got, newWant), err)
	}
}

func TestSessionFencesAfterFailedCommitAndRecovers(t *testing.T) {
	layouts := testLayouts()
	base := readyDevice(t, layouts)
	faulty := &failDataDevice{Device: base, dataStart: layouts.Data.FirstBlock}
	session, _, err := Open(context.Background(), faulty, layouts)
	if err != nil {
		t.Fatal(err)
	}
	want := bytes.Repeat([]byte{0x72}, int(layouts.Data.BlocksPerPage*layouts.Data.Geometry.BytesPerBlock))
	result, err := session.Commit(context.Background(), 1, 91, []storagewalpreparecommit.PageImage{{PageID: 0, Image: want}})
	if err != errDataWrite || len(result.Log.Committed) != 3 || !result.Frontier.Published || result.Applied {
		t.Fatalf("failed Commit receipt=%+v err=%v", result, err)
	}
	if page, err := session.ReadPage(context.Background(), 0); page != nil || err != storageexclusive.ErrRecoveryRequired {
		t.Fatalf("fenced ReadPage=(%v,%v)", page, err)
	}
	var fresh *memoryblockdevice.Memory
	report, err := session.Recover(context.Background(), func(_ context.Context, current blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		if current != faulty {
			t.Fatalf("restart got %p, want exact bound device %p", current, faulty)
		}
		var restartErr error
		fresh, restartErr = base.Restart()
		return fresh, restartErr
	})
	if err != nil || !report.Ready || !report.Reopen.Ready {
		t.Fatalf("Recover=(%+v,%v)", report, err)
	}
	page, err := session.ReadPage(context.Background(), 0)
	if err != nil || !bytes.Equal(page, want) {
		t.Fatalf("recovered page equal=%v err=%v", bytes.Equal(page, want), err)
	}
}

func TestSessionRecoveryDoesNotPublishBeforeRecoveryFinishes(t *testing.T) {
	layouts := testLayouts()
	base := readyDevice(t, layouts)
	faulty := &failDataDevice{Device: base, dataStart: layouts.Data.FirstBlock}
	session, _, err := Open(context.Background(), faulty, layouts)
	if err != nil {
		t.Fatal(err)
	}
	image := bytes.Repeat([]byte{0x39}, int(layouts.Data.BlocksPerPage*layouts.Data.Geometry.BytesPerBlock))
	if _, err := session.Commit(context.Background(), 1, 101, []storagewalpreparecommit.PageImage{{PageID: 0, Image: image}}); err != errDataWrite {
		t.Fatalf("commit fault=%v", err)
	}
	fresh, err := base.Restart()
	if err != nil {
		t.Fatal(err)
	}
	blocking := &blockingReadDevice{Device: fresh, started: make(chan struct{}), resume: make(chan struct{})}
	recoveryDone := make(chan error, 1)
	go func() {
		_, err := session.Recover(context.Background(), func(context.Context, blockdevicecontract.Device) (blockdevicecontract.Device, error) {
			return blocking, nil
		})
		recoveryDone <- err
	}()
	waitFor(t, blocking.started)
	waitCtx := &waitSignalContext{Context: context.Background(), waiting: make(chan struct{})}
	readDone := make(chan error, 1)
	readEntered := make(chan struct{}, 1)
	go func() {
		page, err := session.ReadPage(waitCtx, 0)
		if err == nil {
			readEntered <- struct{}{}
			if !bytes.Equal(page, image) {
				err = errors.New("reader saw pre-recovery data")
			}
		}
		readDone <- err
	}()
	waitFor(t, waitCtx.waiting)
	select {
	case err := <-recoveryDone:
		t.Fatalf("Recover returned before lower recovery was released: %v", err)
	case err := <-readDone:
		t.Fatalf("waiting reader returned before recovery finished: %v", err)
	default:
	}
	close(blocking.resume)
	if err := waitFor(t, recoveryDone); err != nil {
		t.Fatal(err)
	}
	if err := waitFor(t, readDone); err != nil {
		t.Fatal(err)
	}
	select {
	case <-readEntered:
	default:
		t.Fatal("foreground reader did not enter after recovery")
	}
}

func FuzzSessionGateHistory(f *testing.F) {
	f.Add([]byte{0, 1, 2, 3})
	f.Add([]byte{1, 1, 0, 2})
	f.Add([]byte{3, 0, 1, 2})
	f.Fuzz(func(t *testing.T, history []byte) {
		if len(history) > 8 {
			history = history[:8]
		}
		layouts := testLayouts()
		device := readyDevice(t, layouts)
		session, report, err := Open(context.Background(), device, layouts)
		if err != nil || session == nil || !report.Ready {
			t.Fatalf("Open=(%v,%v)", report, err)
		}
		for ordinal, command := range history {
			switch command % 4 {
			case 0:
				if _, err := session.ReadPage(context.Background(), 0); err != nil {
					t.Fatal(err)
				}
			case 1:
				image := bytes.Repeat([]byte{command}, int(layouts.Data.BlocksPerPage*layouts.Data.Geometry.BytesPerBlock))
				_, _ = session.Commit(context.Background(), 1, uint64(ordinal+1), []storagewalpreparecommit.PageImage{{PageID: 0, Image: image}})
			case 2:
				_, _ = session.Advance(context.Background(), 2)
			case 3:
				_, err := session.Recover(context.Background(), func(_ context.Context, current blockdevicecontract.Device) (blockdevicecontract.Device, error) {
					memory, ok := current.(*memoryblockdevice.Memory)
					if !ok {
						return nil, errors.New("unexpected device type")
					}
					return memory.Restart()
				})
				if err != nil {
					t.Fatal(err)
				}
			}
		}
	})
}
