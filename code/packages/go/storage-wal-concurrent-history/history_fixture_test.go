package storagewalconcurrenthistory

import (
	"bytes"
	"context"
	"errors"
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
	storageclienthistoryorder "github.com/adhithyan15/coding-adventures/code/packages/go/storage-client-history-order"
	storageexclusivedevice "github.com/adhithyan15/coding-adventures/code/packages/go/storage-exclusive-device"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storageparallelworkers "github.com/adhithyan15/coding-adventures/code/packages/go/storage-parallel-workers"
	storageregisterhistory "github.com/adhithyan15/coding-adventures/code/packages/go/storage-register-history"
	storagewalcheckpointadvance "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-advance"
	storagewalcheckpointpublication "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-publication"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalredoapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply"
	storagewalreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reopen"
	storagewalreservation "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reservation"
	storagewalscan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-scan"
)

var errWrongBlockDevice = errors.New("unexpected block device type")
var errTimedBoundaryCut = errors.New("injected timed HDD publication cut")

var readyRecord = storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1}

var scenarios = [][]plannedOperation{
	{
		{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: "alpha"}},
		{kind: storageregisterhistory.Get},
		{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: ""}},
		{kind: storageregisterhistory.Get},
		{kind: storageregisterhistory.Delete},
		{kind: storageregisterhistory.Get},
		{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: string([]byte{0x00, 0xff, 0x80, 'x'})}},
	},
	{
		{kind: storageregisterhistory.Get},
		{kind: storageregisterhistory.Delete},
		{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: "second"}},
		{kind: storageregisterhistory.Get},
		{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: ""}},
		{kind: storageregisterhistory.Delete},
		{kind: storageregisterhistory.Get},
	},
	{
		{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: ""}},
		{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: string([]byte{0xff, 0x00})}},
		{kind: storageregisterhistory.Get},
		{kind: storageregisterhistory.Delete},
		{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: "z"}},
		{kind: storageregisterhistory.Get},
		{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: "last"}},
	},
}

type plannedOperation struct {
	kind  storageregisterhistory.Kind
	value storageregisterhistory.Value
}

type countedDevice struct {
	base    blockdevicecontract.Device
	reads   atomic.Int64
	writes  atomic.Int64
	flushes atomic.Int64
}

type boundaryCutDevice struct {
	base        blockdevicecontract.Device
	failWriteAt int64
	failFlushAt int64
	writes      int64
	flushes     int64
}

func (device *boundaryCutDevice) Geometry() blockdevicecontract.Geometry {
	return device.base.Geometry()
}
func (device *boundaryCutDevice) ReadBlock(block int64) ([]byte, error) {
	return device.base.ReadBlock(block)
}
func (device *boundaryCutDevice) WriteBlock(block int64, data []byte) error {
	device.writes++
	if device.failWriteAt != 0 && device.writes == device.failWriteAt {
		return errTimedBoundaryCut
	}
	return device.base.WriteBlock(block, data)
}
func (device *boundaryCutDevice) Flush() error {
	device.flushes++
	if device.failFlushAt != 0 && device.flushes == device.failFlushAt {
		return errTimedBoundaryCut
	}
	return device.base.Flush()
}

func (device *countedDevice) Geometry() blockdevicecontract.Geometry { return device.base.Geometry() }
func (device *countedDevice) ReadBlock(block int64) ([]byte, error) {
	device.reads.Add(1)
	return device.base.ReadBlock(block)
}
func (device *countedDevice) WriteBlock(block int64, data []byte) error {
	device.writes.Add(1)
	return device.base.WriteBlock(block, data)
}
func (device *countedDevice) Flush() error {
	device.flushes.Add(1)
	return device.base.Flush()
}
func (device *countedDevice) counts() [3]int64 {
	return [3]int64{device.reads.Load(), device.writes.Load(), device.flushes.Load()}
}
func (device *countedDevice) reset() {
	device.reads.Store(0)
	device.writes.Store(0)
	device.flushes.Store(0)
}

func TestMemoryReadyConcurrentClientHistoryBatches(t *testing.T) {
	base, err := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 512, BytesPerBlock: 8})
	if err != nil {
		t.Fatal(err)
	}
	runHistoryBatches(t, base, func(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		memory, ok := device.(*memoryblockdevice.Memory)
		if !ok {
			return nil, errWrongBlockDevice
		}
		return memory.Restart()
	})
}

func TestTimedHDDSparseReadyConcurrentClientHistoryBatches(t *testing.T) {
	base, err := hddsparseblockdevice.New(hddgeometry.Geometry{Cylinders: 1, Surfaces: 1, SectorsPerTrack: 512})
	if err != nil {
		t.Fatal(err)
	}
	runHistoryBatches(t, base, func(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		hdd, ok := device.(*hddsparseblockdevice.Device)
		if !ok {
			return nil, errWrongBlockDevice
		}
		return hdd.Restart()
	})
}

func restartTimedHDD(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
	hdd, ok := device.(*hddsparseblockdevice.Device)
	if !ok {
		return nil, errWrongBlockDevice
	}
	return hdd.Restart()
}

func TestTimedHDDSparseReadyCommitBoundaryCutsAndColdReopen(t *testing.T) {
	cases := []struct {
		name           string
		failWriteAt    int64
		failFlushAt    int64
		wantValue      storageregisterhistory.Value
		wantRecords    int
		wantAck        int
		wantDataCut    bool
		wantDataBlocks int64
	}{
		{name: "before-first-log-write", failWriteAt: 1, wantValue: storageregisterhistory.Value{Present: true, Bytes: "old"}},
		{name: "before-first-log-barrier", failFlushAt: 1, wantValue: storageregisterhistory.Value{Present: true, Bytes: "old"}},
		{name: "after-begin-before-commit", failWriteAt: 8, wantValue: storageregisterhistory.Value{Present: true, Bytes: "old"}, wantRecords: 1, wantAck: 1},
		{name: "after-log-before-data-write", failWriteAt: 22, wantValue: storageregisterhistory.Value{Present: true, Bytes: "new"}, wantRecords: 3, wantAck: 3, wantDataCut: true},
		{name: "after-data-write-before-barrier", failFlushAt: 4, wantValue: storageregisterhistory.Value{Present: true, Bytes: "new"}, wantRecords: 3, wantAck: 3, wantDataCut: true, wantDataBlocks: 1},
	}
	for _, tc := range cases {
		t.Run(tc.name, func(t *testing.T) {
			base, err := hddsparseblockdevice.New(hddgeometry.Geometry{Cylinders: 1, Surfaces: 1, SectorsPerTrack: 512})
			if err != nil {
				t.Fatal(err)
			}
			deviceLayouts := makeLayouts(base.Geometry())
			setup, err := storageexclusivedevice.Open(base)
			if err != nil {
				t.Fatal(err)
			}
			err = setup.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
				if _, initializeErr := storagewalcheckpointpublication.Initialize(device, deviceLayouts.log, deviceLayouts.data, deviceLayouts.checkpoint); initializeErr != nil {
					return initializeErr
				}
				pager, openErr := storagepageio.Open(device, deviceLayouts.data)
				if openErr != nil {
					return openErr
				}
				initial, encodeErr := encodeRegisterValue(storageregisterhistory.Value{Present: true, Bytes: "old"})
				if encodeErr != nil {
					return encodeErr
				}
				if _, writeErr := pager.WritePage(0, initial); writeErr != nil {
					return writeErr
				}
				return device.Flush()
			})
			if err != nil {
				t.Fatalf("initialize old register: %v", err)
			}
			fault := &boundaryCutDevice{base: base, failWriteAt: tc.failWriteAt, failFlushAt: tc.failFlushAt}
			gate, err := storageexclusivedevice.Open(fault)
			if err != nil {
				t.Fatal(err)
			}
			newPage, err := encodeRegisterValue(storageregisterhistory.Value{Present: true, Bytes: "new"})
			if err != nil {
				t.Fatal(err)
			}
			var receipt storagewalreadycommit.Result
			err = gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
				var commitErr error
				receipt, commitErr = storagewalreadycommit.Commit(device, deviceLayouts.log, deviceLayouts.data, deviceLayouts.checkpoint, 1, 7001, []storagewalpreparecommit.PageImage{{PageID: 0, Image: newPage}})
				return commitErr
			})
			if err != errTimedBoundaryCut {
				t.Fatalf("commit cut=(%+v,%v), want injected boundary", receipt, err)
			}
			if receipt.Commit.Log.AcknowledgedRecords != tc.wantAck {
				t.Fatalf("acknowledged WAL prefix=%d want=%d receipt=%+v", receipt.Commit.Log.AcknowledgedRecords, tc.wantAck, receipt)
			}
			if receipt.Checkpoint != readyRecord {
				t.Fatalf("cut lost Ready authorization receipt: %+v", receipt)
			}
			if tc.wantDataCut {
				if receipt.Commit.Data != (storagewalredoapply.Receipt{Interrupted: true, PageID: 0, RecordLSN: 2, WrittenBlocks: tc.wantDataBlocks}) {
					t.Fatalf("data cut receipt=%+v want written blocks=%d", receipt.Commit.Data, tc.wantDataBlocks)
				}
			} else if receipt.Commit.Data != (storagewalredoapply.Receipt{}) {
				t.Fatalf("pre-data cut has a data receipt: %+v", receipt.Commit.Data)
			}
			verifyCold := func(device blockdevicecontract.Device) (blockdevicecontract.Device, storagewalreopen.Result, storagewalscan.Scan, storageregisterhistory.Value) {
				t.Helper()
				openGate, openErr := storageexclusivedevice.Open(device)
				if openErr != nil {
					t.Fatal(openErr)
				}
				var reopened storagewalreopen.Result
				var manifest storagewalscan.Scan
				var value storageregisterhistory.Value
				openErr = openGate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
					var reopenErr error
					reopened, reopenErr = storagewalreopen.Reopen(held, deviceLayouts.log, deviceLayouts.data, deviceLayouts.checkpoint)
					if reopenErr != nil {
						return reopenErr
					}
					pager, pagerErr := storagepageio.Open(held, deviceLayouts.data)
					if pagerErr != nil {
						return pagerErr
					}
					page, readErr := pager.ReadPage(0)
					if readErr != nil {
						return readErr
					}
					value, readErr = decodeRegisterValue(page)
					if readErr != nil {
						return readErr
					}
					_, manifest, readErr = storagewalreservation.Capture(held, deviceLayouts.log)
					return readErr
				})
				if openErr != nil {
					t.Fatalf("cold reopen: %v", openErr)
				}
				if value != tc.wantValue || len(manifest.Records) != tc.wantRecords {
					t.Fatalf("cold image value=%+v records=%d want=%+v/%d", value, len(manifest.Records), tc.wantValue, tc.wantRecords)
				}
				if manifest.Tail != storagewalscan.Vacant || manifest.TailPage != int64(tc.wantRecords) {
					t.Fatalf("cold WAL tail=%+v want vacant page %d", manifest, tc.wantRecords)
				}
				for index, record := range manifest.Records {
					wantKind := []storagewalrecord.Kind{storagewalrecord.BeginTransaction, storagewalrecord.WritePageImage, storagewalrecord.CommitTransaction}[index]
					if record.LSN != uint64(index+1) || record.TxID != 7001 || record.Kind != wantKind {
						t.Fatalf("cold WAL rank %d=%+v", index, record)
					}
				}
				wantReplay := storagewalredoapply.Receipt{}
				if tc.wantRecords == 3 {
					wantReplay.AcknowledgedWrites = 1
				}
				if reopened.Observed != readyRecord || reopened.Ready != readyRecord || reopened.Resume != (storagewalcheckpointadvance.Report{}) ||
					reopened.Replay.LastLSN != uint64(tc.wantRecords) || reopened.Replay.Replay != wantReplay {
					t.Fatalf("cold reopen receipt=%+v records=%d want replay=%+v", reopened, tc.wantRecords, wantReplay)
				}
				next, restartErr := restartTimedHDD(device)
				if restartErr != nil {
					t.Fatal(restartErr)
				}
				return next, reopened, manifest, value
			}
			crashed, err := base.Restart()
			if err != nil {
				t.Fatal(err)
			}
			first, _, firstManifest, firstValue := verifyCold(crashed)
			second, _, secondManifest, secondValue := verifyCold(first)
			if firstValue != secondValue || !reflect.DeepEqual(firstManifest.Records, secondManifest.Records) {
				t.Fatalf("second cold reopen changed durable result: first=%+v/%+v second=%+v/%+v", firstValue, firstManifest.Records, secondValue, secondManifest.Records)
			}
			_ = second
		})
	}
}

func runHistoryBatches(t *testing.T, initialDevice blockdevicecontract.Device, restart func(blockdevicecontract.Device) (blockdevicecontract.Device, error)) {
	runHistoryBatchesFrom(t, initialDevice, restart, scenarios, storageregisterhistory.Value{})
}

func runHistoryBatchesFrom(
	t *testing.T,
	initialDevice blockdevicecontract.Device,
	restart func(blockdevicecontract.Device) (blockdevicecontract.Device, error),
	batches [][]plannedOperation,
	initialValue storageregisterhistory.Value,
) {
	t.Helper()
	base := initialDevice
	geometry := base.Geometry()
	deviceLayouts := makeLayouts(geometry)
	initial := initialValue
	var rank atomic.Uint64
	var committedRecords []storagewalrecord.Record
	seenTransactions := make(map[uint64]bool)
	totalWrites := 0

	for batchIndex, plans := range batches {
		observed := &countedDevice{base: base}
		gate, err := storageexclusivedevice.Open(observed)
		if err != nil {
			t.Fatalf("batch %d open device: %v", batchIndex, err)
		}
		if batchIndex == 0 {
			var initialization storagewalcheckpointpublication.Receipt
			err := gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
				var initializeErr error
				initialization, initializeErr = storagewalcheckpointpublication.Initialize(device, deviceLayouts.log, deviceLayouts.data, deviceLayouts.checkpoint)
				if initializeErr != nil {
					return initializeErr
				}
				if initialValue.Present {
					image, encodeErr := encodeRegisterValue(initialValue)
					if encodeErr != nil {
						return encodeErr
					}
					pager, openErr := storagepageio.Open(device, deviceLayouts.data)
					if openErr != nil {
						return openErr
					}
					if _, writeErr := pager.WritePage(0, image); writeErr != nil {
						return writeErr
					}
					return device.Flush()
				}
				return nil
			})
			if err != nil || !initialization.Confirmed || initialization.AlreadyCurrent {
				t.Fatalf("batch %d initialize Ready checkpoint=(%+v,%v)", batchIndex, initialization, err)
			}
			observed.reset()
			assertInvalidEpochNoEffects(t, gate, observed, deviceLayouts)
		}

		operations, receipts, transactionIDs, executionOrder := executeOverlappingWorkers(t, gate, deviceLayouts.data, plans, batchIndex, &rank)
		if len(plans) == 2 && plans[0].kind == storageregisterhistory.Put && plans[1].kind == storageregisterhistory.Get {
			if !reflect.DeepEqual(executionOrder, []int{0, 1}) || operations[1].Value != plans[0].value {
				t.Fatalf("put/read overlap order=%v read=%+v, want acknowledged put value=%+v", executionOrder, operations[1].Value, plans[0].value)
			}
		}
		writeReceipts := make([]int, 0, len(plans))
		for index, plan := range plans {
			if plan.kind == storageregisterhistory.Put || plan.kind == storageregisterhistory.Delete {
				writeReceipts = append(writeReceipts, index)
			}
		}
		if len(writeReceipts) == 0 {
			t.Fatalf("batch %d did not exercise a durable write", batchIndex)
		}
		batchRecords := make([]storagewalrecord.Record, 0, len(writeReceipts)*3)
		for _, index := range writeReceipts {
			transactionID := transactionIDs[index]
			if transactionID == 0 || seenTransactions[transactionID] {
				t.Fatalf("transaction ID %d is absent or duplicated", transactionID)
			}
			seenTransactions[transactionID] = true
			receipt := receipts[index]
			if receipt.Checkpoint != readyRecord || receipt.Commit.Log.AcknowledgedRecords != 3 || !receipt.Commit.Log.LastAppend.Acknowledged || len(receipt.Commit.Log.Committed) != 3 || receipt.Commit.Data != (storagewalredoapply.Receipt{AcknowledgedWrites: 1}) {
				t.Fatalf("batch %d op %d exact write receipt=%+v", batchIndex, index, receipt)
			}
			if got := receipt.Commit.Log.Committed[0]; got.Kind != storagewalrecord.BeginTransaction || got.TxID != transactionID {
				t.Fatalf("batch %d op %d begin receipt=%+v", batchIndex, index, got)
			}
			if got := receipt.Commit.Log.Committed[1]; got.Kind != storagewalrecord.WritePageImage || got.TxID != transactionID || got.PageID != 0 || len(got.Image) != registerPageBytes {
				t.Fatalf("batch %d op %d image receipt=%+v", batchIndex, index, got)
			}
			if got := receipt.Commit.Log.Committed[2]; got.Kind != storagewalrecord.CommitTransaction || got.TxID != transactionID {
				t.Fatalf("batch %d op %d commit receipt=%+v", batchIndex, index, got)
			}
			batchRecords = append(batchRecords, receipt.Commit.Log.Committed...)
		}
		sort.Slice(batchRecords, func(left, right int) bool { return batchRecords[left].LSN < batchRecords[right].LSN })
		for _, record := range batchRecords {
			if record.LSN != uint64(len(committedRecords)+1) {
				t.Fatalf("batch %d WAL record LSN=%d after %d committed records", batchIndex, record.LSN, len(committedRecords))
			}
			committedRecords = append(committedRecords, record)
		}
		totalWrites += len(writeReceipts)

		restarted, err := restart(base)
		if err != nil {
			t.Fatalf("batch %d restart: %v", batchIndex, err)
		}
		restartedObserved := &countedDevice{base: restarted}
		restartedGate, err := storageexclusivedevice.Open(restartedObserved)
		if err != nil {
			t.Fatalf("batch %d restarted gate: %v", batchIndex, err)
		}
		finalReadIndex := len(operations)
		operations = append(operations, storageregisterhistory.Operation{
			Interval: storageclienthistoryorder.Interval{Begin: rank.Add(1)},
			Kind:     storageregisterhistory.Get,
		})
		var reopened storagewalreopen.Result
		var finalValue storageregisterhistory.Value
		var manifest storagewalscan.Scan
		err = restartedGate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
			var reopenErr error
			reopened, reopenErr = storagewalreopen.Reopen(device, deviceLayouts.log, deviceLayouts.data, deviceLayouts.checkpoint)
			if reopenErr != nil {
				return reopenErr
			}
			pager, openErr := storagepageio.Open(device, deviceLayouts.data)
			if openErr != nil {
				return openErr
			}
			page, readErr := pager.ReadPage(0)
			if readErr != nil {
				return readErr
			}
			finalValue, readErr = decodeRegisterValue(page)
			if readErr != nil {
				return readErr
			}
			_, manifest, readErr = storagewalreservation.Capture(device, deviceLayouts.log)
			return readErr
		})
		operations[finalReadIndex].Interval.End = rank.Add(1)
		operations[finalReadIndex].Value = finalValue
		if err != nil {
			t.Fatalf("batch %d restart/read/manifest: %v", batchIndex, err)
		}
		if reopened.Observed != readyRecord || reopened.Ready != readyRecord || reopened.Resume != (storagewalcheckpointadvance.Report{}) {
			t.Fatalf("batch %d reopened checkpoint=%+v", batchIndex, reopened)
		}
		if reopened.Replay.LastLSN != uint64(len(committedRecords)) || reopened.Replay.Replay != (storagewalredoapply.Receipt{AcknowledgedWrites: totalWrites}) {
			t.Fatalf("batch %d replay receipt=%+v want writes=%d lsn=%d", batchIndex, reopened.Replay, totalWrites, len(committedRecords))
		}
		if manifest.Tail != storagewalscan.Vacant || manifest.TailPage != int64(len(committedRecords)) || manifest.Cause != nil || !reflect.DeepEqual(manifest.Records, committedRecords) {
			t.Fatalf("batch %d restarted WAL manifest tail=%+v records=%d expected=%d", batchIndex, manifest, len(manifest.Records), len(committedRecords))
		}
		assertDetachedManifest(t, restartedGate, deviceLayouts.log, manifest, committedRecords)

		if operations[0].Interval.Begin >= operations[1].Interval.Begin || operations[1].Interval.Begin >= operations[0].Interval.End {
			t.Fatalf("batch %d did not force overlapping invocation intervals: first=%+v second=%+v", batchIndex, operations[0].Interval, operations[1].Interval)
		}
		masks, err := predecessorMasks(operations)
		if err != nil {
			t.Fatalf("batch %d interval masks: %v", batchIndex, err)
		}
		for index := range plans {
			if masks[finalReadIndex]&(uint64(1)<<uint(index)) == 0 {
				t.Fatalf("final read is missing real-time predecessor bit %d: %064b", index, masks[finalReadIndex])
			}
		}
		originalOperations := append([]storageregisterhistory.Operation(nil), operations...)
		checked, err := checkCompleteHistory(initial, operations)
		if err != nil || !checked.Admitted || len(checked.Order) != len(operations) {
			t.Fatalf("batch %d history not admitted: result=%+v err=%v ops=%+v", batchIndex, checked, err, operations)
		}
		if !reflect.DeepEqual(operations, originalOperations) {
			t.Fatalf("batch %d model modified recorded history", batchIndex)
		}
		naturalOrder := append(append([]int(nil), executionOrder...), finalReadIndex)
		naturalValue, err := replayWitness(initial, operations, naturalOrder)
		if err != nil || naturalValue != finalValue {
			t.Fatalf("batch %d observed serial order %v replay=(%+v,%v), final value=%+v", batchIndex, naturalOrder, naturalValue, err, finalValue)
		}
		repeated, err := checkCompleteHistory(initial, operations)
		if err != nil || !reflect.DeepEqual(repeated.Order, checked.Order) {
			t.Fatalf("batch %d witness is not stable: first=%v repeated=%v err=%v", batchIndex, checked.Order, repeated.Order, err)
		}
		witness := append([]int(nil), checked.Order...)
		checked.Order[0] = -1
		if repeated.Order[0] < 0 {
			t.Fatalf("batch %d caller witness aliases repeated result", batchIndex)
		}
		replayedValue, err := replayWitness(initial, operations, witness)
		if err != nil || replayedValue != finalValue {
			t.Fatalf("batch %d witness replay=(%+v,%v), restarted value=%+v", batchIndex, replayedValue, err, finalValue)
		}
		initial = finalValue
		base = restarted
	}
}

func executeOverlappingWorkers(
	t *testing.T,
	gate *storageexclusivedevice.Gate,
	data storagepagelayout.Layout,
	plans []plannedOperation,
	batchIndex int,
	rank *atomic.Uint64,
) ([]storageregisterhistory.Operation, []storagewalreadycommit.Result, []uint64, []int) {
	t.Helper()
	if len(plans) < 2 || len(plans) > 7 {
		t.Fatalf("fixture has %d client operations; want two through seven", len(plans))
	}
	operations := make([]storageregisterhistory.Operation, len(plans))
	receipts := make([]storagewalreadycommit.Result, len(plans))
	transactionIDs := make([]uint64, len(plans))
	executionOrder := make([]int, 0, len(plans))
	firstInside := make(chan struct{})
	secondBegan := make(chan struct{})
	releaseFirst := make(chan struct{})
	var releaseOnce sync.Once
	release := func() { releaseOnce.Do(func() { close(releaseFirst) }) }
	workerSet := make([]storageparallelworkers.Worker, len(plans))
	for index, plan := range plans {
		index, plan := index, plan
		workerSet[index] = func(ctx context.Context) error {
			if index > 0 {
				<-firstInside
			}
			begin := rank.Add(1)
			recorded := storageregisterhistory.Operation{Interval: storageclienthistoryorder.Interval{Begin: begin}, Kind: plan.kind, Value: plan.value}
			recordOperation(operations, index, recorded)
			if index == 1 {
				close(secondBegan)
			}
			defer func() { operations[index].Interval.End = rank.Add(1) }()
			return gate.Run(ctx, func(_ context.Context, device blockdevicecontract.Device) error {
				executionOrder = append(executionOrder, index)
				if index == 0 {
					close(firstInside)
					<-releaseFirst
				}
				if plan.kind == storageregisterhistory.Get {
					pager, err := storagepageio.Open(device, data)
					if err != nil {
						return err
					}
					page, err := pager.ReadPage(0)
					if err != nil {
						return err
					}
					observed, err := decodeRegisterValue(page)
					if err != nil {
						return err
					}
					operations[index].Value = observed
					return nil
				}
				value := plan.value
				if plan.kind == storageregisterhistory.Delete {
					value = storageregisterhistory.Value{}
				}
				image, err := encodeRegisterValue(value)
				if err != nil {
					return err
				}
				transactionID := uint64(1_000 + batchIndex*10 + index)
				transactionIDs[index] = transactionID
				retainedImage := append([]byte(nil), image...)
				result, err := storagewalreadycommit.Commit(device, makeLayouts(device.Geometry()).log, data, makeLayouts(device.Geometry()).checkpoint, 1, transactionID, []storagewalpreparecommit.PageImage{{PageID: 0, Image: image}})
				if err != nil {
					return err
				}
				for byteIndex := range image {
					image[byteIndex] ^= 0xff
				}
				if !bytes.Equal(result.Commit.Log.Committed[1].Image, retainedImage) {
					return errors.New("commit receipt aliases caller image bytes")
				}
				receipts[index] = result
				return nil
			})
		}
	}
	type batchResult struct {
		report storageparallelworkers.Report
		err    error
	}
	finished := make(chan batchResult, 1)
	go func() {
		report, err := storageparallelworkers.Execute(context.Background(), workerSet)
		finished <- batchResult{report: report, err: err}
	}()
	awaitChannel(t, firstInside, "first gated client operation")
	awaitChannel(t, secondBegan, "second overlapping client invocation")
	release()
	result := awaitResult(t, finished)
	if result.err != nil || len(result.report.Outcomes) != len(workerSet) {
		t.Fatalf("batch %d worker result=(%+v,%v)", batchIndex, result.report, result.err)
	}
	for index, outcome := range result.report.Outcomes {
		if outcome != nil {
			t.Fatalf("batch %d worker %d outcome=%v", batchIndex, index, outcome)
		}
	}
	return operations, receipts, transactionIDs, executionOrder
}

func assertInvalidEpochNoEffects(t *testing.T, gate *storageexclusivedevice.Gate, device *countedDevice, deviceLayouts layouts) {
	t.Helper()
	for _, epoch := range []uint64{0, 9_007_199_254_740_992} {
		before := device.counts()
		var result storagewalreadycommit.Result
		err := gate.Run(context.Background(), func(_ context.Context, held blockdevicecontract.Device) error {
			var commitErr error
			result, commitErr = storagewalreadycommit.Commit(held, deviceLayouts.log, deviceLayouts.data, deviceLayouts.checkpoint, epoch, 99_999, nil)
			return commitErr
		})
		if err != storagewalreadycommit.ErrInvalidEpoch || !zeroReadyResult(result) {
			t.Fatalf("invalid epoch %d result=(%+v,%v)", epoch, result, err)
		}
		if after := device.counts(); after != before {
			t.Fatalf("invalid epoch %d touched device counts %v -> %v", epoch, before, after)
		}
	}
}

func zeroReadyResult(result storagewalreadycommit.Result) bool {
	return result.Checkpoint == (storagewalcheckpointrecord.Record{}) &&
		result.Commit.Log.AcknowledgedRecords == 0 && result.Commit.Log.LastLSN == 0 &&
		!result.Commit.Log.LastAppend.Attempted && result.Commit.Log.Committed == nil &&
		result.Commit.Data == (storagewalredoapply.Receipt{})
}

func assertDetachedManifest(t *testing.T, gate *storageexclusivedevice.Gate, log storagepagelayout.Layout, manifest storagewalscan.Scan, expected []storagewalrecord.Record) {
	t.Helper()
	for index := range manifest.Records {
		if manifest.Records[index].Kind != storagewalrecord.WritePageImage {
			continue
		}
		if len(manifest.Records[index].Image) == 0 {
			t.Fatal("write manifest has no page image")
		}
		manifest.Records[index].Image[0] ^= 0xff
		var recaptured storagewalscan.Scan
		err := gate.Run(context.Background(), func(_ context.Context, device blockdevicecontract.Device) error {
			_, captured, err := storagewalreservation.Capture(device, log)
			recaptured = captured
			return err
		})
		if err != nil || !reflect.DeepEqual(recaptured.Records, expected) {
			t.Fatalf("detached record manifest changed durable WAL: err=%v", err)
		}
		return
	}
	t.Fatal("no write record available for manifest ownership check")
}

func awaitChannel(t *testing.T, channel <-chan struct{}, name string) {
	t.Helper()
	select {
	case <-channel:
	case <-time.After(5 * time.Second):
		t.Fatalf("timed out waiting for %s", name)
	}
}

func awaitResult[T any](t *testing.T, channel <-chan T) T {
	t.Helper()
	select {
	case result := <-channel:
		return result
	case <-time.After(10 * time.Second):
		t.Fatal("timed out waiting for worker batch")
		var zero T
		return zero
	}
}

func TestRejectsInjectedStaleSuccessfulRead(t *testing.T) {
	operations := []storageregisterhistory.Operation{
		{Interval: storageclienthistoryorder.Interval{Begin: 1, End: 2}, Kind: storageregisterhistory.Put, Value: storageregisterhistory.Value{Present: true, Bytes: "new"}},
		{Interval: storageclienthistoryorder.Interval{Begin: 3, End: 4}, Kind: storageregisterhistory.Get, Value: storageregisterhistory.Value{Present: true, Bytes: "old"}},
	}
	result, err := storageregisterhistory.Check(storageregisterhistory.Value{Present: true, Bytes: "old"}, operations)
	if err != nil || result.Admitted || result.Order != nil {
		t.Fatalf("injected stale successful read was admitted: result=%+v err=%v", result, err)
	}
}

func TestRejectsHistoryMissingDurableWrite(t *testing.T) {
	operations := []storageregisterhistory.Operation{
		{Interval: storageclienthistoryorder.Interval{Begin: 3, End: 4}, Kind: storageregisterhistory.Get, Value: storageregisterhistory.Value{Present: true, Bytes: "durable"}},
	}
	result, err := storageregisterhistory.Check(storageregisterhistory.Value{}, operations)
	if err != nil || result.Admitted || result.Order != nil {
		t.Fatalf("history omitting a durable write was admitted: result=%+v err=%v", result, err)
	}
}

func TestRegisterPageValueEncodingPreservesBytesAndPresence(t *testing.T) {
	for _, value := range []storageregisterhistory.Value{
		{},
		{Present: true},
		{Present: true, Bytes: string([]byte{0, 0xff, 0x80, 'A'})},
	} {
		page, err := encodeRegisterValue(value)
		if err != nil {
			t.Fatal(err)
		}
		got, err := decodeRegisterValue(page)
		if err != nil || got != value {
			t.Fatalf("round-trip (%+v,%v), want %+v", got, err, value)
		}
	}
	if _, err := encodeRegisterValue(storageregisterhistory.Value{Bytes: "noncanonical absent"}); err != errRegisterEncoding {
		t.Fatalf("malformed absent value encode error=%v", err)
	}
	if _, err := decodeRegisterValue(make([]byte, registerPageBytes-1)); err != errRegisterPageWidth {
		t.Fatalf("short page error=%v", err)
	}
	bad := make([]byte, registerPageBytes)
	bad[0] = 2
	if _, err := decodeRegisterValue(bad); err != errRegisterEncoding {
		t.Fatalf("unknown marker error=%v", err)
	}
	bad[0], bad[1] = 1, byte(maximumValueBytes+1)
	if _, err := decodeRegisterValue(bad); err != errRegisterEncoding {
		t.Fatalf("oversized payload error=%v", err)
	}
	bad[1] = 0
	bad[len(bad)-1] = 1
	if _, err := decodeRegisterValue(bad); err != errRegisterEncoding {
		t.Fatalf("nonzero padding error=%v", err)
	}
}

func FuzzReadyWALClientHistories(f *testing.F) {
	f.Add([]byte{0, 0, 2, 1, 1, 'a', 0, 0, 2, 0})
	f.Add([]byte{1, 5, 0, 2, 1, 0xff, 0x80, 1, 3, 0, 0, 0, 2, 4, 1, 9})
	f.Add([]byte{1, 0, 6, 1, 0, 0, 1, 1, 3, 4, 5, 6, 7, 8, 9})
	putThenRead := make([]byte, 68)
	putThenRead[0] = 1 // present initial state
	putThenRead[1] = 1
	putThenRead[2] = 0  // first initial byte; also selects four generated operations
	putThenRead[3] = 1  // Put
	putThenRead[4] = 0  // present empty value
	putThenRead[12] = 0 // Get
	putThenRead[63] = 0 // no rotation
	putThenRead[64] = 0 // preserve Put before Get
	putThenRead[65] = 0 // restart after the first pair
	f.Add(putThenRead)
	otherControls := append([]byte(nil), putThenRead...)
	otherControls[64] = 1
	otherControls[65] = 2
	f.Add(otherControls)
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 68 {
			input = input[:68]
		}
		at := func(index int) byte {
			if index >= len(input) {
				return byte(index*37 + 11)
			}
			return input[index]
		}
		initial := storageregisterhistory.Value{}
		if at(0)&1 != 0 {
			length := int(at(1) % (maximumValueBytes + 1))
			value := make([]byte, length)
			for index := range value {
				value[index] = at(2 + index)
			}
			initial = storageregisterhistory.Value{Present: true, Bytes: string(value)}
		}
		count := 4 + int(at(2)%3)
		plans := make([]plannedOperation, count)
		hasWrite := false
		for index := range plans {
			offset := 3 + index*9
			kind := storageregisterhistory.Kind(at(offset)%3 + 1)
			plan := plannedOperation{kind: kind}
			if kind == storageregisterhistory.Put {
				length := int(at(offset+1) % (maximumValueBytes + 1))
				value := make([]byte, length)
				for byteIndex := range value {
					value[byteIndex] = at(offset + 2 + byteIndex)
				}
				plan.value = storageregisterhistory.Value{Present: true, Bytes: string(value)}
				hasWrite = true
			} else if kind == storageregisterhistory.Delete {
				hasWrite = true
			}
			plans[index] = plan
		}
		if !hasWrite {
			length := int(at(61) % (maximumValueBytes + 1))
			value := make([]byte, length)
			for index := range value {
				value[index] = at(62 + index)
			}
			plans[0] = plannedOperation{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: string(value)}}
		}
		// Rotate and optionally reverse operation indices to vary which request
		// wins the gate while retaining the same bounded worker overlap.
		shift := int(at(63) % byte(count))
		rotated := append(append([]plannedOperation(nil), plans[shift:]...), plans[:shift]...)
		if at(64)&1 != 0 {
			for left, right := 0, len(rotated)-1; left < right; left, right = left+1, right-1 {
				rotated[left], rotated[right] = rotated[right], rotated[left]
			}
		}

		boundary := 2 + int(at(65)%byte(count-3))
		batches := [][]plannedOperation{rotated[:boundary], rotated[boundary:]}
		for _, batch := range batches {
			hasWrite := false
			for _, plan := range batch {
				if plan.kind == storageregisterhistory.Put || plan.kind == storageregisterhistory.Delete {
					hasWrite = true
				}
			}
			if !hasWrite {
				batch[0] = plannedOperation{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: string([]byte{at(66), at(67)})}}
			}
		}
		base, err := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 512, BytesPerBlock: 8})
		if err != nil {
			t.Fatal(err)
		}
		runHistoryBatchesFrom(t, base, func(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
			memory, ok := device.(*memoryblockdevice.Memory)
			if !ok {
				return nil, errWrongBlockDevice
			}
			return memory.Restart()
		}, batches, initial)
	})
}

func TestReadyWALWriteThenReadObservesAcknowledgedEmptyValue(t *testing.T) {
	base, err := memoryblockdevice.New(blockdevicecontract.Geometry{BlockCount: 512, BytesPerBlock: 8})
	if err != nil {
		t.Fatal(err)
	}
	runHistoryBatchesFrom(t, base, func(device blockdevicecontract.Device) (blockdevicecontract.Device, error) {
		memory, ok := device.(*memoryblockdevice.Memory)
		if !ok {
			return nil, errWrongBlockDevice
		}
		return memory.Restart()
	}, [][]plannedOperation{{
		{kind: storageregisterhistory.Put, value: storageregisterhistory.Value{Present: true, Bytes: ""}},
		{kind: storageregisterhistory.Get},
	}}, storageregisterhistory.Value{Present: true, Bytes: "before"})
}

func FuzzRegisterHistoryFixture(f *testing.F) {
	f.Add([]byte{1, 0x00, 0xff, 4, 1, 1, 2, 0, 0, 0, 3, 4, 1, 1, 0xff, 0x80})
	f.Add([]byte{0, 0, 0, 3, 2, 3, 4, 0, 0, 0, 5, 6, 3, 1, 0, 0})
	f.Add([]byte{})
	f.Fuzz(func(t *testing.T, input []byte) {
		if len(input) > 64 {
			input = input[:64]
		}
		if len(input) < 4 {
			input = append(append([]byte(nil), input...), make([]byte, 4-len(input))...)
		}
		initial := storageregisterhistory.Value{Present: input[0]&1 != 0}
		if initial.Present {
			initial.Bytes = string(input[1:3])
		}
		count := int(input[3] % 5)
		operations := make([]storageregisterhistory.Operation, count)
		for index := range operations {
			start := 4 + index*6
			var bytes [6]byte
			if start < len(input) {
				copy(bytes[:], input[start:min(start+len(bytes), len(input))])
			}
			kind := storageregisterhistory.Kind(bytes[0]%3 + 1)
			value := storageregisterhistory.Value{Present: bytes[1]&1 != 0, Bytes: string([]byte{bytes[4], bytes[5]})}
			switch kind {
			case storageregisterhistory.Get:
				if !value.Present {
					value.Bytes = ""
				}
			case storageregisterhistory.Put:
				value.Present = true
			case storageregisterhistory.Delete:
				value = storageregisterhistory.Value{}
			}
			begin := uint64(index*2 + 1)
			operations[index] = storageregisterhistory.Operation{
				Interval: storageclienthistoryorder.Interval{Begin: begin, End: begin + 1},
				Kind:     kind,
				Value:    value,
			}
		}
		result, err := storageregisterhistory.Check(initial, operations)
		if err != nil {
			t.Fatal(err)
		}
		if result.Admitted {
			if _, err := replayWitness(initial, operations, result.Order); err != nil {
				t.Fatalf("checker admitted invalid witness %v: %v", result.Order, err)
			}
		}
		page, err := encodeRegisterValue(storageregisterhistory.Value{Present: true, Bytes: string(input[:min(len(input), maximumValueBytes)])})
		if err != nil {
			t.Fatal(err)
		}
		if _, err := decodeRegisterValue(page); err != nil {
			t.Fatal(err)
		}
	})
}
