package storagebplusconcurrenthistory

import (
	"bytes"
	"context"
	"errors"
	"fmt"
	"reflect"
	"sort"
	"sync"
	"sync/atomic"
	"testing"
	"time"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddsparseblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagebpluscataloglookup "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-catalog-lookup"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagebplusroottransaction "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-transaction"
	storagebplusrootwriteplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-write-plan"
	storageclienthistoryorder "github.com/adhithyan15/coding-adventures/code/packages/go/storage-client-history-order"
	storageexclusivedevice "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exclusive-device"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageparallelworkers "github.com/adhithyan15/coding-adventures/code/packages/go/storage-parallel-workers"
	storageregisterhistory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-register-history"
	storagewalcheckpointpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reopen"
	storagewalreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
)

const (
	blockBytes              = int64(8)
	pageBytes               = int64(64)
	logPageCount            = int64(24)
	logBlocksPerPage        = int64(14)
	dataPageCount           = int64(64)
	dataBlocksPerPage       = pageBytes / blockBytes
	checkpointBlocksPerPage = int64(5)
	catalogPageID           = int64(1)
	rootLeafPageID          = int64(5)
	rightLeafPageID         = int64(6)
	newRootPageID           = int64(7)
	readyEpoch              = uint64(1)
	historyCount            = 20
)

var readyCheckpoint = storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: readyEpoch}
var errInjectedHistoryCut = errors.New("injected B+ history device cut")

type historyCutEvent struct {
	kind  byte
	block int64
}

type historyCutDevice struct {
	inner  blockdevicecontract.Device
	failAt int
	events []historyCutEvent
	failed bool
}

func (device *historyCutDevice) Geometry() blockdevicecontract.Geometry {
	return device.inner.Geometry()
}
func (device *historyCutDevice) ReadBlock(block int64) ([]byte, error) {
	return device.inner.ReadBlock(block)
}
func (device *historyCutDevice) WriteBlock(block int64, data []byte) error {
	device.events = append(device.events, historyCutEvent{kind: 'w', block: block})
	if !device.failed && len(device.events)-1 == device.failAt {
		device.failed = true
		return errInjectedHistoryCut
	}
	return device.inner.WriteBlock(block, data)
}
func (device *historyCutDevice) Flush() error {
	device.events = append(device.events, historyCutEvent{kind: 'f'})
	if !device.failed && len(device.events)-1 == device.failAt {
		device.failed = true
		return errInjectedHistoryCut
	}
	return device.inner.Flush()
}

type deviceLayouts struct {
	log        storagepagelayout.Layout
	data       storagepagelayout.Layout
	checkpoint storagepagelayout.Layout
}

func layoutsFor(geometry blockdevicecontract.Geometry, placement int) deviceLayouts {
	shift := int64(placement % 13)
	logFirst := shift
	dataFirst := logFirst + logPageCount*logBlocksPerPage + 1 + int64(placement%5)
	checkpointFirst := dataFirst + dataPageCount*dataBlocksPerPage + 2 + int64(placement%3)
	return deviceLayouts{
		log: storagepagelayout.Layout{
			Geometry: geometry, FirstBlock: logFirst,
			PageCount: logPageCount, BlocksPerPage: logBlocksPerPage,
		},
		data: storagepagelayout.Layout{
			Geometry: geometry, FirstBlock: dataFirst,
			PageCount: dataPageCount, BlocksPerPage: dataBlocksPerPage,
		},
		checkpoint: storagepagelayout.Layout{
			Geometry: geometry, FirstBlock: checkpointFirst,
			PageCount: 2, BlocksPerPage: checkpointBlocksPerPage,
		},
	}
}

type plannedOperation struct {
	kind  storageregisterhistory.Kind
	value storageregisterhistory.Value
}

type upsertEvidence struct {
	transactionID uint64
	result        storagebplusroottransaction.Result
	key           []byte
	value         storageregisterhistory.Value
}

type actualHistoryConfig struct {
	initial            storageregisterhistory.Value
	known              storageregisterhistory.Value
	workerPlans        []plannedOperation
	restartBeforeBatch bool
}

func TestMemoryConcurrentBPlusHistories(t *testing.T) {
	for history := 0; history < historyCount/2; history++ {
		history := history
		t.Run(fmt.Sprintf("history-%02d", history), func(t *testing.T) {
			geometry := blockdevicecontract.Geometry{BlockCount: 1024, BytesPerBlock: blockBytes}
			device, err := memoryblockdevice.New(geometry)
			if err != nil {
				t.Fatal(err)
			}
			runOneHistory(t, device, func(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
				memory, ok := device.(*memoryblockdevice.Memory)
				if !ok {
					return nil, fmt.Errorf("unexpected memory restart device %T", device)
				}
				return memory.Restart()
			}, history)
		})
	}
}

func TestTimedHDDSparseConcurrentBPlusHistories(t *testing.T) {
	for history := historyCount / 2; history < historyCount; history++ {
		history := history
		t.Run(fmt.Sprintf("history-%02d", history), func(t *testing.T) {
			device, err := hddsparseblockdevice.New(hddgeometry.Geometry{Cylinders: 2, Surfaces: 1, SectorsPerTrack: 512})
			if err != nil {
				t.Fatal(err)
			}
			runOneHistory(t, device, func(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
				hdd, ok := device.(*hddsparseblockdevice.Device)
				if !ok {
					return nil, fmt.Errorf("unexpected HDD restart device %T", device)
				}
				return hdd.Restart()
			}, history)
		})
	}
}

func TestTimedHDDBPlusHistoryWALAndDataCuts(t *testing.T) {
	hdd, err := hddsparseblockdevice.New(hddgeometry.Geometry{Cylinders: 2, Surfaces: 1, SectorsPerTrack: 512})
	if err != nil {
		t.Fatal(err)
	}
	layouts := layoutsFor(hdd.Geometry(), 303)
	key := []byte("cut-key")
	gate, err := storageexclusivedevice.Open(hdd)
	if err != nil {
		t.Fatal(err)
	}
	var initialized storagewalcheckpointpublication.Receipt
	if err := gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		var err error
		initialized, err = storagewalcheckpointpublication.Initialize(held, layouts.log, layouts.data, layouts.checkpoint)
		return err
	}); err != nil || !initialized.Confirmed {
		t.Fatalf("initialize timed HDD=%+v err=%v", initialized, err)
	}
	var seed storagebplusroottransaction.Result
	if err := gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		var err error
		seed, err = storagebplusroottransaction.Seed(held, layouts.log, layouts.data, layouts.checkpoint, readyEpoch, txID(303, 1), catalogPageID, rootLeafPageID)
		return err
	}); err != nil {
		t.Fatal(err)
	}
	assertSeedReceipt(t, seed)
	oldValue := storageregisterhistory.Value{Present: true, Bytes: "old-value"}
	oldWrite := applyUpsert(t, gate, layouts, key, oldValue, txID(303, 2), nil, nil)
	assertUpsertReceipt(t, oldWrite, rootLeafPageID, key, oldValue)
	baseRecords := captureWALRecords(t, gate, layouts.log)
	baseline, err := hdd.Restart()
	if err != nil {
		t.Fatal(err)
	}
	newValue := storageregisterhistory.Value{Present: true, Bytes: "new-value"}
	newTx := txID(303, 3)
	oldPager, err := storagepageio.Open(baseline, layouts.data)
	if err != nil {
		t.Fatal(err)
	}
	oldLeafImage, err := oldPager.ReadPage(rootLeafPageID)
	if err != nil {
		t.Fatal(err)
	}
	traceBase, err := baseline.Restart()
	if err != nil {
		t.Fatal(err)
	}
	trace := &historyCutDevice{inner: traceBase, failAt: -1}
	traceGate, err := storageexclusivedevice.Open(trace)
	if err != nil {
		t.Fatal(err)
	}
	var successful storagebplusroottransaction.Result
	if err := traceGate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		var err error
		successful, err = storagebplusroottransaction.Upsert(held, layouts.log, layouts.data, layouts.checkpoint, readyEpoch, newTx,
			storagebplusrootwriteplan.Destinations{Catalog: catalogPageID, RightLeaf: rightLeafPageID, NewRoot: newRootPageID}, key, []byte(newValue.Bytes))
		return err
	}); err != nil {
		t.Fatalf("calibration upsert: %v", err)
	}
	if len(trace.events) == 0 || trace.events[0].kind != 'w' {
		t.Fatalf("unexpected first transaction effect: %+v", trace.events)
	}
	firstDataWrite := -1
	dataEnd := layouts.data.FirstBlock + layouts.data.PageCount*layouts.data.BlocksPerPage
	for index, event := range trace.events {
		if event.kind == 'w' && event.block >= layouts.data.FirstBlock && event.block < dataEnd {
			firstDataWrite = index
			break
		}
	}
	if firstDataWrite < 0 {
		t.Fatalf("successful transaction trace had no data write: %+v", trace.events)
	}
	newRecords := append(append([]storagewalrecord.Record(nil), baseRecords...), successful.Commit.Commit.Log.Committed...)
	for _, cut := range []struct {
		name        string
		event       int
		want        storageregisterhistory.Value
		wantRecords []storagewalrecord.Record
	}{
		{name: "before-first-WAL-write", event: 0, want: oldValue, wantRecords: baseRecords},
		{name: "after-WAL-before-first-data-write", event: firstDataWrite, want: newValue, wantRecords: newRecords},
	} {
		t.Run(cut.name, func(t *testing.T) {
			trial, err := baseline.Restart()
			if err != nil {
				t.Fatal(err)
			}
			device := &historyCutDevice{inner: trial, failAt: cut.event}
			cutGate, err := storageexclusivedevice.Open(device)
			if err != nil {
				t.Fatal(err)
			}
			err = cutGate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
				_, err := storagebplusroottransaction.Upsert(held, layouts.log, layouts.data, layouts.checkpoint, readyEpoch, newTx,
					storagebplusrootwriteplan.Destinations{Catalog: catalogPageID, RightLeaf: rightLeafPageID, NewRoot: newRootPageID}, key, []byte(newValue.Bytes))
				return err
			})
			if !device.failed || !errors.Is(err, errInjectedHistoryCut) {
				t.Fatalf("cut attempt err=%v triggered=%v events=%d", err, device.failed, len(device.events))
			}
			first, firstGate, firstOpen := restartAndReopen(t, trial, func(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
				hdd, ok := device.(*hddsparseblockdevice.Device)
				if !ok {
					return nil, fmt.Errorf("unexpected cut restart device %T", device)
				}
				return hdd.Restart()
			}, layouts)
			if firstOpen.Replay.LastLSN != uint64(len(cut.wantRecords)) {
				t.Fatalf("cut recovery rank=%d, want %d", firstOpen.Replay.LastLSN, len(cut.wantRecords))
			}
			assertWALManifest(t, firstGate, layouts.log, 303, cut.wantRecords)
			value, found, err := readUnderGate(t, firstGate, layouts.data, catalogPageID, key)
			if err != nil || !found || !bytes.Equal(value, []byte(cut.want.Bytes)) {
				t.Fatalf("first cold image=(%x,%v,%v), want=%x", value, found, err, cut.want.Bytes)
			}
			assertCatalogRoot(t, firstGate, layouts.data)
			assertFinalLeaf(t, firstGate, layouts.data, key, value)
			_, secondGate, secondOpen := restartAndReopen(t, first, func(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
				hdd, ok := device.(*hddsparseblockdevice.Device)
				if !ok {
					return nil, fmt.Errorf("unexpected second restart device %T", device)
				}
				return hdd.Restart()
			}, layouts)
			if secondOpen.Replay.LastLSN != firstOpen.Replay.LastLSN {
				t.Fatalf("second cold rank=%d, first=%d", secondOpen.Replay.LastLSN, firstOpen.Replay.LastLSN)
			}
			assertWALManifest(t, secondGate, layouts.log, 303, cut.wantRecords)
			secondValue, secondFound, secondErr := readUnderGate(t, secondGate, layouts.data, catalogPageID, key)
			if secondErr != nil || !secondFound || !bytes.Equal(secondValue, []byte(cut.want.Bytes)) {
				t.Fatalf("second cold image=(%x,%v,%v), want=%x", secondValue, secondFound, secondErr, cut.want.Bytes)
			}
			assertCatalogRoot(t, secondGate, layouts.data)
			assertFinalLeaf(t, secondGate, layouts.data, key, secondValue)
		})
	}
	t.Run("acknowledged-commit-removed-from-durable-history", func(t *testing.T) {
		committed := successful.Commit.Commit.Log.Committed
		if len(committed) != 3 || committed[2].Kind != storagewalrecord.CommitTransaction {
			t.Fatalf("calibration commit framing=%+v", committed)
		}
		logPager, err := storagepageio.Open(traceBase, layouts.log)
		if err != nil {
			t.Fatal(err)
		}
		dataPager, err := storagepageio.Open(traceBase, layouts.data)
		if err != nil {
			t.Fatal(err)
		}
		if _, err := logPager.WritePage(int64(committed[2].LSN-1), make([]byte, int(layouts.log.BlocksPerPage*blockBytes))); err != nil {
			t.Fatalf("remove acknowledged commit slot: %v", err)
		}
		if _, err := dataPager.WritePage(rootLeafPageID, oldLeafImage); err != nil {
			t.Fatalf("restore old durable leaf for omitted-commit control: %v", err)
		}
		if err := logPager.Flush(); err != nil {
			t.Fatal(err)
		}
		omitted, omittedGate, omittedOpen := restartAndReopen(t, traceBase, func(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
			hdd, ok := device.(*hddsparseblockdevice.Device)
			if !ok {
				return nil, fmt.Errorf("unexpected omission restart device %T", device)
			}
			return hdd.Restart()
		}, layouts)
		wantPrefix := append(append([]storagewalrecord.Record(nil), baseRecords...), committed[:2]...)
		if omittedOpen.Replay.LastLSN != uint64(len(wantPrefix)) {
			t.Fatalf("omitted-commit recovery rank=%d, want unfinished prefix %d", omittedOpen.Replay.LastLSN, len(wantPrefix))
		}
		if omittedOpen.Replay.Replay.AcknowledgedWrites != 3 {
			t.Fatalf("omitted-commit acknowledged writes=%d, want seed plus old value", omittedOpen.Replay.Replay.AcknowledgedWrites)
		}
		assertWALManifest(t, omittedGate, layouts.log, 303, wantPrefix)
		value, found, err := readUnderGate(t, omittedGate, layouts.data, catalogPageID, key)
		if err != nil || !found || !bytes.Equal(value, []byte(oldValue.Bytes)) {
			t.Fatalf("removed acknowledged commit exposed=(%x,%v,%v), want old=%x", value, found, err, oldValue.Bytes)
		}
		assertCatalogRoot(t, omittedGate, layouts.data)
		assertFinalLeaf(t, omittedGate, layouts.data, key, value)
		_, secondGate, secondOpen := restartAndReopen(t, omitted, func(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
			hdd, ok := device.(*hddsparseblockdevice.Device)
			if !ok {
				return nil, fmt.Errorf("unexpected omitted-commit second restart device %T", device)
			}
			return hdd.Restart()
		}, layouts)
		if secondOpen.Replay.LastLSN != omittedOpen.Replay.LastLSN {
			t.Fatalf("omitted-commit second rank=%d, first=%d", secondOpen.Replay.LastLSN, omittedOpen.Replay.LastLSN)
		}
		assertWALManifest(t, secondGate, layouts.log, 303, wantPrefix)
		secondValue, secondFound, secondErr := readUnderGate(t, secondGate, layouts.data, catalogPageID, key)
		if secondErr != nil || !secondFound || !bytes.Equal(secondValue, []byte(oldValue.Bytes)) {
			t.Fatalf("second omitted-commit image=(%x,%v,%v), want old=%x", secondValue, secondFound, secondErr, oldValue.Bytes)
		}
		assertCatalogRoot(t, secondGate, layouts.data)
		assertFinalLeaf(t, secondGate, layouts.data, key, secondValue)
	})
}

func TestAcknowledgedPropagatedPutIsVisibleToCatalogGet(t *testing.T) {
	geometry := blockdevicecontract.Geometry{BlockCount: 1024, BytesPerBlock: blockBytes}
	device, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	config := actualHistoryConfig{
		initial: storageregisterhistory.Value{Present: true, Bytes: "old-value"},
		known:   storageregisterhistory.Value{Present: true, Bytes: "new-value"},
		workerPlans: []plannedOperation{
			{kind: storageregisterhistory.Get},
			{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: "worker1"}},
			{kind: storageregisterhistory.Get},
			{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: "worker2"}},
			{kind: storageregisterhistory.Get},
		},
	}
	runOneHistoryConfigured(t, device, func(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		memory, ok := device.(*memoryblockdevice.Memory)
		if !ok {
			return nil, fmt.Errorf("unexpected restart device %T", device)
		}
		return memory.Restart()
	}, 101, config)
}

func runOneHistory(
	t *testing.T,
	base blockdevicecontract.Device,
	restart func(blockdevicecontract.Device) (blockdevicecontract.Device, error),
	history int,
) {
	config := actualHistoryConfig{
		initial: storageregisterhistory.Value{},
		known:   storageregisterhistory.Value{Present: true},
		workerPlans: []plannedOperation{
			{kind: storageregisterhistory.Get},
			{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true}},
			{kind: storageregisterhistory.Get},
			{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true}},
			{kind: storageregisterhistory.Get},
		},
	}
	if history%2 == 1 {
		config.known.Bytes = fmt.Sprintf("known-%02d", history)
		config.workerPlans[1].value.Bytes = fmt.Sprintf("value-%02d", history)
		config.workerPlans[3].value.Bytes = fmt.Sprintf("other-%02d", history)
	} else {
		config.workerPlans[3].value.Bytes = string([]byte{byte(history), 0xff, 0x80})
	}
	rotation := history % len(config.workerPlans)
	config.workerPlans = append(append([]plannedOperation(nil), config.workerPlans[rotation:]...), config.workerPlans[:rotation]...)
	runOneHistoryConfigured(t, base, restart, history, config)
}

func runOneHistoryConfigured(
	t *testing.T,
	base blockdevicecontract.Device,
	restart func(blockdevicecontract.Device) (blockdevicecontract.Device, error),
	history int,
	config actualHistoryConfig,
) {
	t.Helper()
	layouts := layoutsFor(base.Geometry(), history)
	gate, err := storageexclusivedevice.Open(base)
	if err != nil {
		t.Fatal(err)
	}
	var initialization storagewalcheckpointpublication.Receipt
	err = gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		var initErr error
		initialization, initErr = storagewalcheckpointpublication.Initialize(
			held, layouts.log, layouts.data, layouts.checkpoint,
		)
		return initErr
	})
	if err != nil || !initialization.Confirmed || initialization.AlreadyCurrent {
		t.Fatalf("Ready initialization receipt=%+v err=%v", initialization, err)
	}

	key := []byte(fmt.Sprintf("key-%02d", history))
	var seed storagebplusroottransaction.Result
	err = gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		var seedErr error
		seed, seedErr = storagebplusroottransaction.Seed(
			held, layouts.log, layouts.data, layouts.checkpoint,
			readyEpoch, txID(history, 1), catalogPageID, rootLeafPageID,
		)
		return seedErr
	})
	if err != nil {
		t.Fatalf("seed B+ root: %v", err)
	}
	assertSeedReceipt(t, seed)
	var setup *upsertEvidence
	knownOperation := 2
	if config.initial.Present {
		written := applyUpsert(t, gate, layouts, key, config.initial, txID(history, 2), nil, nil)
		assertUpsertReceipt(t, written, rootLeafPageID, key, config.initial)
		setup = &written
		knownOperation = 3
	}
	if value, found, lookupErr := readUnderGate(t, gate, layouts.data, catalogPageID, key); lookupErr != nil || found != config.initial.Present || (found && !bytes.Equal(value, []byte(config.initial.Bytes))) {
		t.Fatalf("initial tree lookup=(%x,%v,%v), want present=%v value=%x", value, found, lookupErr, config.initial.Present, config.initial.Bytes)
	}

	var clock atomic.Uint64
	operations := make([]storageregisterhistory.Operation, 8)
	initial := config.initial
	knownValue := config.known
	known := applyUpsert(t, gate, layouts, key, knownValue, txID(history, knownOperation), &clock, &operations[0])
	assertUpsertReceipt(t, known, rootLeafPageID, key, knownValue)
	if value, found, lookupErr := readUnderGate(t, gate, layouts.data, catalogPageID, key); lookupErr != nil || !found || !bytes.Equal(value, []byte(knownValue.Bytes)) {
		t.Fatalf("lookup after completed upsert=(%x,%v,%v), want present %x", value, found, lookupErr, knownValue.Bytes)
	}
	operations[1] = storageregisterhistory.Operation{
		Interval: storageclienthistoryorder.Interval{Begin: clock.Add(1)},
		Kind:     storageregisterhistory.Get,
	}
	observedValue, found, lookupErr := readUnderGate(t, gate, layouts.data, catalogPageID, key)
	operations[1].Interval.End = clock.Add(1)
	if lookupErr != nil || !found {
		t.Fatalf("known post-upsert lookup found=%v err=%v", found, lookupErr)
	}
	operations[1].Value = storageregisterhistory.Value{Present: true, Bytes: string(observedValue)}
	if operations[0].Interval.End >= operations[1].Interval.Begin {
		t.Fatalf("post-upsert lookup did not begin after successful write: put=%+v get=%+v", operations[0].Interval, operations[1].Interval)
	}
	if string(observedValue) != knownValue.Bytes || !knownValue.Present {
		t.Fatalf("acknowledged propagated Put→Get value=%x, want distinct value=%x", observedValue, knownValue.Bytes)
	}
	staleAfterAck := []storageregisterhistory.Operation{
		operations[0],
		{
			Interval: storageclienthistoryorder.Interval{Begin: operations[0].Interval.End + 1, End: operations[0].Interval.End + 2},
			Kind:     storageregisterhistory.Get,
			Value:    initial,
		},
	}
	staleCheck, staleErr := storageregisterhistory.Check(initial, staleAfterAck)
	if staleErr != nil || staleCheck.Admitted {
		t.Fatalf("stale post-ack success was accepted: result=%+v err=%v", staleCheck, staleErr)
	}
	if config.restartBeforeBatch {
		var midReopened storagewalreopen.Result
		base, gate, midReopened = restartAndReopen(t, base, restart, layouts)
		wantWrites := 3
		if setup != nil {
			wantWrites++
		}
		if midReopened.Replay.Replay.AcknowledgedWrites != wantWrites {
			t.Fatalf("mid-history reopen writes=%d, want %d", midReopened.Replay.Replay.AcknowledgedWrites, wantWrites)
		}
	}

	workerPlans := config.workerPlans
	workerOperations, writes := executeOverlappingBatch(t, gate, layouts, key, workerPlans, history, knownOperation+1, &clock)
	copy(operations[2:7], workerOperations)
	for index, evidence := range writes {
		assertUpsertReceipt(t, evidence, rootLeafPageID, key, evidence.value)
		if evidence.transactionID == known.transactionID || evidence.transactionID == 0 {
			t.Fatalf("history %d write %d has duplicate/zero transaction ID %d", history, index, evidence.transactionID)
		}
	}
	if len(writes) != 2 {
		t.Fatalf("history %d writes=%d, want two concurrent puts", history, len(writes))
	}

	restarted, restartedGate, reopened := restartAndReopen(t, base, restart, layouts)
	wantRecordCount := uint64(13)
	wantWriteCount := 5
	if setup != nil {
		wantRecordCount += 3
		wantWriteCount++
	}
	if reopened.Replay.LastLSN != wantRecordCount || reopened.Replay.Replay.AcknowledgedWrites != wantWriteCount {
		t.Fatalf("replay receipt=%+v, want %d records and %d durable page writes", reopened.Replay, wantRecordCount, wantWriteCount)
	}
	operations[7] = storageregisterhistory.Operation{
		Interval: storageclienthistoryorder.Interval{Begin: clock.Add(1)},
		Kind:     storageregisterhistory.Get,
	}
	finalBytes, finalFound, lookupErr := readUnderGate(t, restartedGate, layouts.data, catalogPageID, key)
	operations[7].Interval.End = clock.Add(1)
	if lookupErr != nil || !finalFound {
		t.Fatalf("restarted final lookup found=%v err=%v", finalFound, lookupErr)
	}
	operations[7].Value = storageregisterhistory.Value{Present: true, Bytes: string(finalBytes)}
	assertCatalogRoot(t, restartedGate, layouts.data)
	assertFinalLeaf(t, restartedGate, layouts.data, key, finalBytes)
	_, secondGate, secondOpen := restartAndReopen(t, restarted, restart, layouts)
	if secondOpen.Replay.LastLSN != reopened.Replay.LastLSN || secondOpen.Replay.Replay.AcknowledgedWrites != reopened.Replay.Replay.AcknowledgedWrites {
		t.Fatalf("second cold open replay=%+v, first=%+v", secondOpen.Replay, reopened.Replay)
	}
	secondBytes, secondFound, secondErr := readUnderGate(t, secondGate, layouts.data, catalogPageID, key)
	if secondErr != nil || !secondFound || !bytes.Equal(secondBytes, finalBytes) {
		t.Fatalf("second cold open value=(%x,%v,%v), first=(%x,true,nil)", secondBytes, secondFound, secondErr, finalBytes)
	}
	assertCatalogRoot(t, secondGate, layouts.data)
	assertFinalLeaf(t, secondGate, layouts.data, key, finalBytes)
	expectedRecords := append([]storagewalrecord.Record(nil), seed.Commit.Commit.Log.Committed...)
	if setup != nil {
		expectedRecords = append(expectedRecords, setup.result.Commit.Commit.Log.Committed...)
	}
	expectedRecords = append(expectedRecords, known.result.Commit.Commit.Log.Committed...)
	for _, evidence := range writes {
		expectedRecords = append(expectedRecords, evidence.result.Commit.Commit.Log.Committed...)
	}
	sort.Slice(expectedRecords, func(left, right int) bool { return expectedRecords[left].LSN < expectedRecords[right].LSN })
	assertWALManifest(t, restartedGate, layouts.log, history, expectedRecords)
	assertWALManifest(t, secondGate, layouts.log, history, expectedRecords)

	if operations[0].Value != (storageregisterhistory.Value{Present: true, Bytes: knownValue.Bytes}) || operations[1].Value.Bytes != knownValue.Bytes {
		t.Fatalf("known write/read changed: put=%+v read=%+v", operations[0], operations[1])
	}
	check, err := storageregisterhistory.Check(initial, operations)
	if err != nil || !check.Admitted || len(check.Order) != len(operations) {
		t.Fatalf("register checker rejected B+ history: result=%+v err=%v ops=%+v", check, err, operations)
	}
	repeated, err := storageregisterhistory.Check(initial, operations)
	if err != nil || !reflect.DeepEqual(check.Order, repeated.Order) {
		t.Fatalf("checker witness changed on repeat: first=%v repeated=%v err=%v", check.Order, repeated.Order, err)
	}
	witness := append([]int(nil), check.Order...)
	check.Order[0] = -1
	replayed, replayErr := replayHistory(initial, operations, witness)
	if replayErr != nil || replayed != operations[7].Value {
		t.Fatalf("replayed witness=(%+v,%v), durable value=%+v", replayed, replayErr, operations[7].Value)
	}
}

func txID(history int, operation int) uint64 { return uint64(history+1)*100 + uint64(operation) }

func restartAndReopen(
	t *testing.T,
	device blockdevicecontract.Device,
	restart func(blockdevicecontract.Device) (blockdevicecontract.Device, error),
	layouts deviceLayouts,
) (blockdevicecontract.Device, *storageexclusivedevice.Gate, storagewalreopen.Result) {
	t.Helper()
	restarted, err := restart(device)
	if err != nil {
		t.Fatalf("restart B+ history: %v", err)
	}
	gate, err := storageexclusivedevice.Open(restarted)
	if err != nil {
		t.Fatal(err)
	}
	var reopened storagewalreopen.Result
	err = gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		var reopenErr error
		reopened, reopenErr = storagewalreopen.Reopen(held, layouts.log, layouts.data, layouts.checkpoint)
		return reopenErr
	})
	if err != nil || reopened.Observed != readyCheckpoint || reopened.Ready != readyCheckpoint {
		t.Fatalf("reopen=(%+v,%v)", reopened, err)
	}
	return restarted, gate, reopened
}

func executeOverlappingBatch(
	t *testing.T,
	gate *storageexclusivedevice.Gate,
	layouts deviceLayouts,
	key []byte,
	plans []plannedOperation,
	history int,
	firstOperation int,
	clock *atomic.Uint64,
) ([]storageregisterhistory.Operation, []upsertEvidence) {
	t.Helper()
	operations := make([]storageregisterhistory.Operation, len(plans))
	evidence := make([]upsertEvidence, len(plans))
	firstInside := make(chan struct{})
	secondBegan := make(chan struct{})
	releaseFirst := make(chan struct{})
	var releaseOnce sync.Once
	release := func() { releaseOnce.Do(func() { close(releaseFirst) }) }
	workers := make([]storageparallelworkers.Worker, len(plans))
	for index, plan := range plans {
		index, plan := index, plan
		workers[index] = func(ctx context.Context) error {
			if index > 0 {
				<-firstInside
			}
			begin := clock.Add(1)
			operations[index] = storageregisterhistory.Operation{
				Interval: storageclienthistoryorder.Interval{Begin: begin},
				Kind:     plan.kind,
				Value:    plan.value,
			}
			if index == 1 {
				close(secondBegan)
			}
			defer func() { operations[index].Interval.End = clock.Add(1) }()
			return gate.Run(ctx, func(_ context.Context, held blockdevicecontract.Device) error {
				if index == 0 {
					close(firstInside)
					<-releaseFirst
				}
				if plan.kind == storageregisterhistory.Get {
					value, found, err := storagebpluscataloglookup.Lookup(held, layouts.data, catalogPageID, key)
					if err != nil {
						return err
					}
					if !found {
						return fmt.Errorf("concurrent lookup unexpectedly missed the inserted key")
					}
					operations[index].Value = storageregisterhistory.Value{Present: true, Bytes: string(value)}
					return nil
				}
				transaction := txID(history, firstOperation+index)
				write, err := applyHeldUpsert(held, layouts, key, plan.value, transaction)
				if err != nil {
					return err
				}
				evidence[index] = write
				return nil
			})
		}
	}
	// Execute the workers on a separate goroutine so the test can release the
	// first callback only after the second invocation has actually begun.
	type batchResult struct {
		report storageparallelworkers.Report
		err    error
	}
	finished := make(chan batchResult, 1)
	go func() {
		report, err := storageparallelworkers.Execute(context.Background(), workers)
		finished <- batchResult{report: report, err: err}
	}()
	await(t, firstInside, "first B+ device callback")
	await(t, secondBegan, "second overlapping B+ invocation")
	release()
	result := awaitResult(t, finished)
	if result.err != nil || len(result.report.Outcomes) != len(plans) {
		t.Fatalf("worker execution report=(%+v,%v)", result.report, result.err)
	}
	for index, outcome := range result.report.Outcomes {
		if outcome != nil {
			t.Fatalf("worker %d returned %v", index, outcome)
		}
	}
	writes := make([]upsertEvidence, 0, 2)
	for index, plan := range plans {
		if plan.kind == storageregisterhistory.Put {
			if evidence[index].transactionID == 0 {
				t.Fatalf("worker %d did not retain its upsert receipt", index)
			}
			writes = append(writes, evidence[index])
		}
	}
	if operations[0].Interval.Begin >= operations[1].Interval.Begin || operations[1].Interval.Begin >= operations[0].Interval.End {
		t.Fatalf("batch did not enforce overlapping intervals: first=%+v second=%+v", operations[0].Interval, operations[1].Interval)
	}
	return operations, writes
}

func applyUpsert(
	t *testing.T,
	gate *storageexclusivedevice.Gate,
	layouts deviceLayouts,
	key []byte,
	value storageregisterhistory.Value,
	tx uint64,
	clock *atomic.Uint64,
	operation *storageregisterhistory.Operation,
) upsertEvidence {
	t.Helper()
	var result storagebplusroottransaction.Result
	var begin uint64
	var end uint64
	if clock != nil {
		begin = clock.Add(1)
	}
	err := gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		resultForCall, err := storagebplusroottransaction.Upsert(
			held, layouts.log, layouts.data, layouts.checkpoint, readyEpoch, tx,
			storagebplusrootwriteplan.Destinations{Catalog: catalogPageID, RightLeaf: rightLeafPageID, NewRoot: newRootPageID},
			key, []byte(value.Bytes),
		)
		result = resultForCall
		return err
	})
	if err != nil {
		t.Fatalf("upsert transaction %d: %v", tx, err)
	}
	if clock != nil {
		end = clock.Add(1)
	}
	if operation != nil {
		*operation = storageregisterhistory.Operation{
			Interval: storageclienthistoryorder.Interval{Begin: begin, End: end},
			Kind:     storageregisterhistory.Put,
			Value:    value,
		}
	}
	return upsertEvidence{transactionID: tx, result: result, key: append([]byte(nil), key...), value: value}
}

func applyHeldUpsert(
	held blockdevicecontract.Device,
	layouts deviceLayouts,
	key []byte,
	value storageregisterhistory.Value,
	tx uint64,
) (upsertEvidence, error) {
	keyInput := append([]byte(nil), key...)
	valueInput := []byte(value.Bytes)
	result, err := storagebplusroottransaction.Upsert(
		held, layouts.log, layouts.data, layouts.checkpoint, readyEpoch, tx,
		storagebplusrootwriteplan.Destinations{Catalog: catalogPageID, RightLeaf: rightLeafPageID, NewRoot: newRootPageID},
		keyInput, valueInput,
	)
	if err != nil {
		return upsertEvidence{}, err
	}
	for index := range keyInput {
		keyInput[index] ^= 0xff
	}
	for index := range valueInput {
		valueInput[index] ^= 0xff
	}
	return upsertEvidence{transactionID: tx, result: result, key: append([]byte(nil), key...), value: value}, nil
}

func assertSeedReceipt(t *testing.T, evidence storagebplusroottransaction.Result) {
	t.Helper()
	commit := evidence.Commit.Commit
	if evidence.PlannedRootID != rootLeafPageID || evidence.Commit.Checkpoint != readyCheckpoint || commit.Log.AcknowledgedRecords != 4 || len(commit.Log.Committed) != 4 || !commit.Log.LastAppend.Acknowledged || commit.Data.AcknowledgedWrites != 2 {
		t.Fatalf("root seed receipt=%+v", evidence)
	}
	wantPages := []int64{rootLeafPageID, catalogPageID}
	if commit.Log.Committed[0].Kind != storagewalrecord.BeginTransaction || commit.Log.Committed[3].Kind != storagewalrecord.CommitTransaction {
		t.Fatalf("seed transaction framing=%+v", commit.Log.Committed)
	}
	for index, pageID := range wantPages {
		record := commit.Log.Committed[index+1]
		if record.Kind != storagewalrecord.WritePageImage || record.PageID != pageID || len(record.Image) != int(pageBytes) {
			t.Fatalf("seed image %d=%+v", index, record)
		}
	}
}

func assertUpsertReceipt(t *testing.T, evidence upsertEvidence, rootID int64, key []byte, value storageregisterhistory.Value) {
	t.Helper()
	commit := evidence.result.Commit.Commit
	if evidence.result.PlannedRootID != rootID || evidence.result.Commit.Checkpoint != readyCheckpoint || commit.Log.AcknowledgedRecords != 3 || len(commit.Log.Committed) != 3 || !commit.Log.LastAppend.Acknowledged || commit.Data.AcknowledgedWrites != 1 {
		t.Fatalf("upsert %d receipt=%+v", evidence.transactionID, evidence.result)
	}
	if commit.Log.Committed[0].Kind != storagewalrecord.BeginTransaction || commit.Log.Committed[0].TxID != evidence.transactionID || commit.Log.Committed[2].Kind != storagewalrecord.CommitTransaction || commit.Log.Committed[2].TxID != evidence.transactionID {
		t.Fatalf("upsert %d framing=%+v", evidence.transactionID, commit.Log.Committed)
	}
	image := commit.Log.Committed[1]
	if image.Kind != storagewalrecord.WritePageImage || image.TxID != evidence.transactionID || image.PageID != rootID || len(image.Image) != int(pageBytes) {
		t.Fatalf("upsert %d unexpectedly allocated pages: %+v", evidence.transactionID, image)
	}
	leaf, err := storagebplusleafpage.Decode(image.Image)
	if err != nil || len(leaf.Entries) != 1 || !bytes.Equal(leaf.Entries[0].Key, key) || !bytes.Equal(leaf.Entries[0].Value, []byte(value.Bytes)) {
		t.Fatalf("upsert %d receipt image leaf=%+v err=%v", evidence.transactionID, leaf, err)
	}
}

func readUnderGate(t *testing.T, gate *storageexclusivedevice.Gate, data storagepagelayout.Layout, catalogID int64, key []byte) ([]byte, bool, error) {
	t.Helper()
	var value []byte
	var found bool
	err := gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		var lookupErr error
		value, found, lookupErr = storagebpluscataloglookup.Lookup(held, data, catalogID, key)
		return lookupErr
	})
	return value, found, err
}

func assertCatalogRoot(t *testing.T, gate *storageexclusivedevice.Gate, data storagepagelayout.Layout) {
	t.Helper()
	var root storagebplusrootpage.Root
	err := gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		pager, err := storagepageio.Open(held, data)
		if err != nil {
			return err
		}
		image, err := pager.ReadPage(catalogPageID)
		if err != nil {
			return err
		}
		root, err = storagebplusrootpage.Decode(image)
		return err
	})
	if err != nil || !root.Present || root.PageID != rootLeafPageID {
		t.Fatalf("catalog root=%+v err=%v", root, err)
	}
}

func assertFinalLeaf(t *testing.T, gate *storageexclusivedevice.Gate, data storagepagelayout.Layout, key, value []byte) {
	t.Helper()
	err := gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		pager, err := storagepageio.Open(held, data)
		if err != nil {
			return err
		}
		image, err := pager.ReadPage(rootLeafPageID)
		if err != nil {
			return err
		}
		leaf, err := storagebplusleafpage.Decode(image)
		if err != nil {
			return err
		}
		if len(leaf.Entries) != 1 || !bytes.Equal(leaf.Entries[0].Key, key) || !bytes.Equal(leaf.Entries[0].Value, value) {
			return fmt.Errorf("final root leaf is not the one-key durable value")
		}
		return nil
	})
	if err != nil {
		t.Fatal(err)
	}
}

func captureWALRecords(t *testing.T, gate *storageexclusivedevice.Gate, log storagepagelayout.Layout) []storagewalrecord.Record {
	t.Helper()
	var records []storagewalrecord.Record
	err := gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		_, captured, err := storagewalreservation.Capture(held, log)
		if err == nil {
			records = captured.Records
		}
		return err
	})
	if err != nil {
		t.Fatalf("capture WAL records: %v", err)
	}
	return records
}

func assertWALManifest(t *testing.T, gate *storageexclusivedevice.Gate, log storagepagelayout.Layout, history int, expected []storagewalrecord.Record) {
	t.Helper()
	var scan struct {
		Tail     storagewalscan.TailKind
		TailPage int64
		Records  []storagewalrecord.Record
		Cause    error
	}
	err := gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		_, captured, err := storagewalreservation.Capture(held, log)
		if err == nil {
			scan.Tail = captured.Tail
			scan.TailPage = captured.TailPage
			scan.Records = captured.Records
			scan.Cause = captured.Cause
		}
		return err
	})
	if err != nil {
		t.Fatalf("capture WAL manifest: %v", err)
	}
	wantRecords := len(expected)
	if len(scan.Records) != wantRecords || scan.Tail != storagewalscan.Vacant || scan.TailPage != int64(wantRecords) || scan.Cause != nil || !reflect.DeepEqual(scan.Records, expected) {
		t.Fatalf("history %d WAL tail=%+v records=%d", history, scan, len(scan.Records))
	}
	unchanged := make([]storagewalrecord.Record, len(scan.Records))
	copy(unchanged, scan.Records)
	for index := range unchanged {
		unchanged[index].Image = append([]byte(nil), scan.Records[index].Image...)
	}
	for index, record := range scan.Records {
		if record.LSN != uint64(index+1) {
			t.Fatalf("history %d WAL physical rank %d has LSN %d", history, index, record.LSN)
		}
	}
	for index := range scan.Records {
		if len(scan.Records[index].Image) != 0 {
			scan.Records[index].Image[0] ^= 0xff
			break
		}
	}
	var detached []storagewalrecord.Record
	err = gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
		_, captured, err := storagewalreservation.Capture(held, log)
		if err == nil {
			detached = captured.Records
		}
		return err
	})
	if err != nil || !reflect.DeepEqual(detached, unchanged) {
		t.Fatalf("recapture detached WAL err=%v records=%d", err, len(detached))
	}
}

func replayHistory(initial storageregisterhistory.Value, operations []storageregisterhistory.Operation, order []int) (storageregisterhistory.Value, error) {
	if len(order) != len(operations) {
		return storageregisterhistory.Value{}, fmt.Errorf("witness length mismatch")
	}
	used := make([]bool, len(operations))
	current := initial
	for _, index := range order {
		if index < 0 || index >= len(operations) || used[index] {
			return storageregisterhistory.Value{}, fmt.Errorf("invalid witness index")
		}
		operation := operations[index]
		for predecessor, prior := range operations {
			if prior.Interval.End < operation.Interval.Begin && !used[predecessor] {
				return storageregisterhistory.Value{}, fmt.Errorf("witness violates real-time precedence")
			}
		}
		switch operation.Kind {
		case storageregisterhistory.Get:
			if operation.Value != current {
				return storageregisterhistory.Value{}, fmt.Errorf("witness contains a stale read")
			}
		case storageregisterhistory.Put:
			current = operation.Value
		case storageregisterhistory.Delete:
			current = storageregisterhistory.Value{}
		default:
			return storageregisterhistory.Value{}, fmt.Errorf("unknown operation")
		}
		used[index] = true
	}
	return current, nil
}

func await(t *testing.T, channel <-chan struct{}, label string) {
	t.Helper()
	select {
	case <-channel:
	case <-time.After(5 * time.Second):
		t.Fatalf("timed out waiting for %s", label)
	}
}

func awaitResult[T any](t *testing.T, channel <-chan T) T {
	t.Helper()
	select {
	case value := <-channel:
		return value
	case <-time.After(5 * time.Second):
		var zero T
		t.Fatal("timed out waiting for worker batch")
		return zero
	}
}

func FuzzBPlusConcurrentRegisterHistory(f *testing.F) {
	f.Add([]byte{0, 1, 2, 0, 3, 4, 5, 6})
	f.Add([]byte{1, 0xff, 0x80, 0, 2, 3, 4, 5, 6, 7})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 64 {
			input = input[:64]
		}
		if len(input) < 2 {
			input = append(append([]byte(nil), input...), make([]byte, 2-len(input))...)
		}
		initial := storageregisterhistory.Value{}
		operations := make([]storageregisterhistory.Operation, 0, 8)
		count := int(input[0] % 8)
		for index := 0; index < count; index++ {
			pos := 1 + index*4
			var cell [4]byte
			if pos < len(input) {
				copy(cell[:], input[pos:min(pos+len(cell), len(input))])
			}
			kind := storageregisterhistory.Kind(cell[0]%3 + 1)
			value := storageregisterhistory.Value{Present: true, Bytes: string([]byte{cell[2], cell[3]})}
			if cell[1]&1 == 0 {
				value.Bytes = ""
			}
			if kind == storageregisterhistory.Delete {
				value = storageregisterhistory.Value{}
			}
			begin := uint64(index*2 + 1)
			operations = append(operations, storageregisterhistory.Operation{
				Interval: storageclienthistoryorder.Interval{Begin: begin, End: begin + 1},
				Kind:     kind, Value: value,
			})
		}
		result, err := storageregisterhistory.Check(initial, operations)
		if err != nil {
			t.Fatal(err)
		}
		if result.Admitted {
			if _, err := replayHistory(initial, operations, result.Order); err != nil {
				t.Fatalf("checker admitted invalid order %v: %v", result.Order, err)
			}
		}
	})
}

func FuzzBPlusConcurrentStorageHistories(f *testing.F) {
	// These seeds differ only in restart and worker rotation bits, so both
	// scheduling boundaries remain part of the reproducible corpus.
	f.Add([]byte{1, 0, 0, 0, 0, 'a', 'b'})
	f.Add([]byte{1, 0, 0, 1, 0, 'a', 'b'})
	f.Add([]byte{1, 0, 0, 0, 1, 'a', 'b'})
	f.Add([]byte{0, 1, 3, 1, 4, 0xff, 0x80, 0})
	f.Add([]byte{0, 1, 3, 2, 4, 0xff, 0x80, 0})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 68 {
			input = input[:68]
		}
		if len(input) < 5 {
			padded := make([]byte, 5)
			copy(padded, input)
			input = padded
		}
		config, history := actualHistoryFromInput(input)
		geometry := blockdevicecontract.Geometry{BlockCount: 1024, BytesPerBlock: blockBytes}
		device, err := memoryblockdevice.New(geometry)
		if err != nil {
			t.Fatal(err)
		}
		runOneHistoryConfigured(t, device, func(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
			memory, ok := device.(*memoryblockdevice.Memory)
			if !ok {
				return nil, fmt.Errorf("unexpected fuzz restart device %T", device)
			}
			return memory.Restart()
		}, history, config)
	})
}

func actualHistoryFromInput(input []byte) (actualHistoryConfig, int) {
	if len(input) > 68 {
		input = input[:68]
	}
	if len(input) < 5 {
		padded := make([]byte, 5)
		copy(padded, input)
		input = padded
	}
	history := int((uint64(input[0])<<24 | uint64(input[1])<<16 | uint64(input[2])<<8 | uint64(input[3])) % 1_000_000)
	// Fold every value byte into one compact value that fits the fixed leaf.
	var payload byte
	for index, value := range input[5:] {
		payload = payload*31 + value + byte(index)
	}
	config := actualHistoryConfig{
		initial:            storageregisterhistory.Value{},
		known:              storageregisterhistory.Value{Present: true, Bytes: string([]byte{'P', payload})},
		workerPlans:        make([]plannedOperation, 5),
		restartBeforeBatch: input[3]&1 != 0,
	}
	if input[1]&1 != 0 {
		config.initial = storageregisterhistory.Value{Present: true, Bytes: string([]byte{'I', payload})}
	}
	positions := [10][2]int{
		{0, 1}, {0, 2}, {0, 3}, {0, 4}, {1, 2},
		{1, 3}, {1, 4}, {2, 3}, {2, 4}, {3, 4},
	}
	putPositions := positions[int(input[2])%len(positions)]
	for index := range config.workerPlans {
		config.workerPlans[index].kind = storageregisterhistory.Get
		if index == putPositions[0] || index == putPositions[1] {
			putValue := string([]byte{'W', byte(index), payload})
			if input[3]&2 != 0 && index == putPositions[0] {
				putValue = ""
			}
			config.workerPlans[index] = plannedOperation{
				kind: storageregisterhistory.Put,
				value: storageregisterhistory.Value{
					Present: true,
					Bytes:   putValue,
				},
			}
		}
	}
	rotation := int(input[4]) % len(config.workerPlans)
	config.workerPlans = append(append([]plannedOperation(nil), config.workerPlans[rotation:]...), config.workerPlans[:rotation]...)
	return config, history
}

func TestRejectsStaleSuccessfulReadControl(t *testing.T) {
	operations := []storageregisterhistory.Operation{
		{Interval: storageclienthistoryorder.Interval{Begin: 1, End: 2}, Kind: storageregisterhistory.Put, Value: storageregisterhistory.Value{Present: true, Bytes: "new"}},
		{Interval: storageclienthistoryorder.Interval{Begin: 3, End: 4}, Kind: storageregisterhistory.Get, Value: storageregisterhistory.Value{Present: true, Bytes: "old"}},
	}
	result, err := storageregisterhistory.Check(storageregisterhistory.Value{Present: true, Bytes: "old"}, operations)
	if err != nil || result.Admitted || result.Order != nil {
		t.Fatalf("stale successful read was admitted: result=%+v err=%v", result, err)
	}
}

func TestRejectsWitnessWithoutRealTimeConstraints(t *testing.T) {
	operations := []storageregisterhistory.Operation{
		{Interval: storageclienthistoryorder.Interval{Begin: 1, End: 2}, Kind: storageregisterhistory.Put, Value: storageregisterhistory.Value{Present: true, Bytes: "first"}},
		{Interval: storageclienthistoryorder.Interval{Begin: 3, End: 4}, Kind: storageregisterhistory.Put, Value: storageregisterhistory.Value{Present: true, Bytes: "second"}},
	}
	if _, err := replayHistory(storageregisterhistory.Value{}, operations, []int{1, 0}); err == nil {
		t.Fatal("witness without real-time predecessor was accepted")
	}
}
