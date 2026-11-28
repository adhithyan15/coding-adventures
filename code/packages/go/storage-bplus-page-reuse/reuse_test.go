package storagebpluspagereuse

import (
	"bytes"
	"errors"
	"reflect"
	"strconv"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	hddgeometry "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-geometry"
	hddsparseblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-sparse-block-device"
	hddwritecrashcuts "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-write-crash-cuts"
	hddwritebackcache "github.com/adhithyan15/coding-adventures/code/packages/go/hdd-writeback-cache"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebpluspagereuseplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-page-reuse-plan"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagepageownershipcell "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-cell"
	storagepageownershipplacement "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-placement"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalcommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-commit"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalreopen "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-reopen"
)

const (
	blockBytes    int64 = 8
	dataPageBytes int64 = 64
	walPageBytes  int64 = 256
	pageID        int64 = 8
	cellID        int64 = 16
)

var (
	errInjectedWrite = errors.New("injected block write refusal")
	errInjectedRead  = errors.New("injected block read refusal")
	errCutAck        = errors.New("barrier acknowledgement was cut")
)

type tracedDevice struct {
	inner            *hddsparseblockdevice.Device
	reads            int
	writes           int
	flushes          int
	failReadAt       int
	shortReadAt      int
	failWriteAt      int
	readAtFirstWrite int
	flushCuts        map[int]hddwritebackcache.BarrierCut
}

func (d *tracedDevice) Geometry() blockdevicecontract.Geometry { return d.inner.Geometry() }
func (d *tracedDevice) ReadBlock(id int64) ([]byte, error) {
	d.reads++
	if d.failReadAt > 0 && d.reads == d.failReadAt {
		return nil, errInjectedRead
	}
	data, err := d.inner.ReadBlock(id)
	if err == nil && d.shortReadAt > 0 && d.reads == d.shortReadAt {
		return data[:len(data)-1], nil
	}
	return data, err
}
func (d *tracedDevice) WriteBlock(id int64, data []byte) error {
	d.writes++
	if d.writes == 1 {
		d.readAtFirstWrite = d.reads
	}
	if d.failWriteAt > 0 && d.writes == d.failWriteAt {
		return errInjectedWrite
	}
	return d.inner.WriteBlock(id, data)
}
func (d *tracedDevice) Flush() error {
	d.flushes++
	cut, ok := d.flushCuts[d.flushes-1]
	if !ok {
		return d.inner.Flush()
	}
	receipt, err := d.inner.FlushWithCut(cut)
	if err != nil {
		return err
	}
	if !receipt.Acknowledged {
		return errCutAck
	}
	return nil
}

type fixture struct {
	inner      *hddsparseblockdevice.Device
	log        storagepagelayout.Layout
	data       storagepagelayout.Layout
	checkpoint storagepagelayout.Layout
	request    storagebpluspagereuseplan.Request
}

func makeFixture(t testing.TB) fixture {
	t.Helper()
	hdd := hddgeometry.Geometry{Cylinders: 2, Surfaces: 8, SectorsPerTrack: 32}
	device, err := hddsparseblockdevice.New(hdd)
	if err != nil {
		t.Fatal(err)
	}
	geometry := device.Geometry()
	log := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: 6, BlocksPerPage: walPageBytes / blockBytes}
	data := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 192, PageCount: 24, BlocksPerPage: dataPageBytes / blockBytes}
	checkpoint := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 400, PageCount: 2, BlocksPerPage: 5}

	dataPager, err := storagepageio.Open(device, data)
	if err != nil {
		t.Fatal(err)
	}
	catalog, err := storagebplusrootpage.Encode(dataPageBytes, 1)
	if err != nil {
		t.Fatal(err)
	}
	leaf, err := storagebplusleafpage.Encode(dataPageBytes, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := dataPager.WritePage(0, catalog); err != nil {
		t.Fatal(err)
	}
	if _, err := dataPager.WritePage(1, leaf); err != nil {
		t.Fatal(err)
	}
	oldPage := bytes.Repeat([]byte{0x7d}, int(dataPageBytes))
	if _, err := dataPager.WritePage(pageID, oldPage); err != nil {
		t.Fatal(err)
	}
	ownerState := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 7, Epoch: 4, CommitLSN: 3}
	ownerPage, err := storagepageownershipcell.EncodePage(dataPageBytes, pageID, ownerState)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := dataPager.WritePage(cellID, ownerPage); err != nil {
		t.Fatal(err)
	}
	cpPager, err := storagepageio.Open(device, checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storagewalcheckpointslot.Stage(storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 5, PreviousLSN: 3})
	if err != nil {
		t.Fatal(err)
	}
	frame[storagewalcheckpointslot.GuardOffset] = 0
	cpPage := make([]byte, int(checkpoint.BlocksPerPage*blockBytes))
	copy(cpPage, frame)
	if _, err := cpPager.WritePage(0, cpPage); err != nil {
		t.Fatal(err)
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
	return fixture{inner: device, log: log, data: data, checkpoint: checkpoint, request: storagebpluspagereuseplan.Request{
		Epoch: 5, TxID: 77, CatalogID: 0, PageID: pageID,
		Managed: storagepageownershipplacement.PageRange{First: 8, Count: 4},
		Cells:   storagepageownershipplacement.PageRange{First: 16, Count: 4}, ExpectedGeneration: 7,
	}}
}

func (f fixture) device(cuts map[int]hddwritebackcache.BarrierCut) *tracedDevice {
	return &tracedDevice{inner: f.inner, flushCuts: cuts}
}

func (f fixture) restart(t testing.TB) *hddsparseblockdevice.Device {
	t.Helper()
	restarted, err := f.inner.Restart()
	if err != nil {
		t.Fatal(err)
	}
	return restarted
}

func readPage(t testing.TB, device blockdevicecontract.Device, layout storagepagelayout.Layout, id int64) []byte {
	t.Helper()
	pager, err := storagepageio.Open(device, layout)
	if err != nil {
		t.Fatal(err)
	}
	page, err := pager.ReadPage(id)
	if err != nil {
		t.Fatal(err)
	}
	return page
}

func readOwner(t testing.TB, device blockdevicecontract.Device, layout storagepagelayout.Layout) storagepagelifecycle.State {
	t.Helper()
	state, err := storagepageownershipcell.DecodePage(readPage(t, device, layout, cellID), pageID)
	if err != nil {
		t.Fatal(err)
	}
	return state
}

func reopen(t testing.TB, f fixture, device *hddsparseblockdevice.Device) (storagewalreopen.Result, error) {
	t.Helper()
	return storagewalreopen.Reopen(device, f.log, f.data, f.checkpoint)
}

func TestReuseClearsThenCommitsAndReopensReusable(t *testing.T) {
	preparedFixture := makeFixture(t)
	prepared, err := storagebpluspagereuseplan.Prepare(preparedFixture.inner, preparedFixture.log, preparedFixture.data, preparedFixture.checkpoint, preparedFixture.request)
	if err != nil {
		t.Fatal(err)
	}
	f := makeFixture(t)
	device := f.device(nil)
	got, err := Reuse(device, f.log, f.data, f.checkpoint, f.request)
	if err != nil {
		t.Fatal(err)
	}
	wantOwner := storagepagelifecycle.State{Phase: storagepagelifecycle.Reusable, Generation: 7}
	if got.Checkpoint != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 5, PreviousLSN: 3}) || !got.ClearAttempted || got.WrittenBlocks != dataPageBytes/blockBytes || !got.Cleared || !got.Reusable || got.PageID != pageID || got.Ownership != wantOwner {
		t.Fatalf("reuse result=%+v", got)
	}
	if got.Commit.Log.AcknowledgedRecords != 3 || len(got.Commit.Log.Committed) != 3 || got.Commit.Data.AcknowledgedWrites != 1 || got.Commit.Data.Interrupted {
		t.Fatalf("commit receipt=%+v", got.Commit)
	}
	if !reflect.DeepEqual(got.Commit.Log.Committed, prepared.Records) {
		t.Fatal("publication changed the preflight's detached three-record transaction")
	}
	restarted := f.restart(t)
	if _, err := reopen(t, f, restarted); err != nil {
		t.Fatal(err)
	}
	if !bytes.Equal(readPage(t, restarted, f.data, pageID), make([]byte, int(dataPageBytes))) || readOwner(t, restarted, f.data) != wantOwner {
		t.Fatal("durable reuse did not retain a zero page and reusable ownership")
	}
	if device.writes == 0 || device.flushes != 5 {
		t.Fatalf("expected one clear barrier, three append barriers and one ownership barrier; writes/flushes=%d/%d", device.writes, device.flushes)
	}
}

func TestReusePreflightRefusalHasZeroResultAndNoWrites(t *testing.T) {
	f := makeFixture(t)
	f.request.ExpectedGeneration++
	device := f.device(nil)
	got, err := Reuse(device, f.log, f.data, f.checkpoint, f.request)
	if err != storagepagelifecycle.ErrGeneration || !reflect.DeepEqual(got, Result{}) {
		t.Fatalf("result/error=(%+v,%v), want zero/ErrGeneration", got, err)
	}
	if device.writes != 0 || device.flushes != 0 {
		t.Fatalf("preflight refusal wrote/flushed %d/%d", device.writes, device.flushes)
	}
}

func TestReuseClearWritePrefixAndBarrierCutsKeepRetiredOwner(t *testing.T) {
	for failedWrite := 1; failedWrite <= int(dataPageBytes/blockBytes); failedWrite++ {
		t.Run("write-prefix-"+strconv.Itoa(failedWrite), func(t *testing.T) {
			f := makeFixture(t)
			device := f.device(nil)
			device.failWriteAt = failedWrite
			got, err := Reuse(device, f.log, f.data, f.checkpoint, f.request)
			if err != errInjectedWrite || !got.ClearAttempted || got.WrittenBlocks != int64(failedWrite-1) || got.Cleared || !reflect.DeepEqual(got.Commit, storagewalcommit.Result{}) || got.Reusable {
				t.Fatalf("result/error=(%+v,%v)", got, err)
			}
			restarted := f.restart(t)
			if _, err := reopen(t, f, restarted); err != nil {
				t.Fatal(err)
			}
			if readOwner(t, restarted, f.data).Phase != storagepagelifecycle.Retired || !bytes.Equal(readPage(t, restarted, f.data, pageID), bytes.Repeat([]byte{0x7d}, int(dataPageBytes))) {
				t.Fatal("unacknowledged volatile clear changed the durable retired page")
			}
		})
	}
	for name, cut := range map[string]hddwritebackcache.BarrierCut{
		"before-first-sector":      {Kind: hddwritebackcache.BeforeFirstSector},
		"after-all-unacknowledged": {Kind: hddwritebackcache.AfterAllMedia},
		"partial-terminal-sector":  {Kind: hddwritebackcache.AtSector, SectorIndex: 3, MediaCut: hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.DuringMediaWrite, WrittenPrefix: intPointer(4)}},
	} {
		t.Run(name, func(t *testing.T) {
			f := makeFixture(t)
			device := f.device(map[int]hddwritebackcache.BarrierCut{0: cut})
			got, err := Reuse(device, f.log, f.data, f.checkpoint, f.request)
			if err != errCutAck || !got.ClearAttempted || got.WrittenBlocks != dataPageBytes/blockBytes || got.Cleared || !reflect.DeepEqual(got.Commit, storagewalcommit.Result{}) || got.Reusable {
				t.Fatalf("result/error=(%+v,%v)", got, err)
			}
			restarted := f.restart(t)
			if _, err := reopen(t, f, restarted); err != nil {
				t.Fatal(err)
			}
			if readOwner(t, restarted, f.data).Phase != storagepagelifecycle.Retired {
				t.Fatal("owner became reusable before clear barrier acknowledgment")
			}
		})
	}
}

func TestReuseEveryWALRecordWritePrefixKeepsExactAppendReceipt(t *testing.T) {
	const writesPerLogPage = int(walPageBytes / blockBytes)
	clearWrites := int(dataPageBytes / blockBytes)
	for recordIndex := 0; recordIndex < 3; recordIndex++ {
		for failedBlock := 1; failedBlock <= writesPerLogPage; failedBlock++ {
			t.Run("record-"+strconv.Itoa(recordIndex+1)+"-block-"+strconv.Itoa(failedBlock), func(t *testing.T) {
				f := makeFixture(t)
				device := f.device(nil)
				device.failWriteAt = clearWrites + recordIndex*writesPerLogPage + failedBlock
				got, err := Reuse(device, f.log, f.data, f.checkpoint, f.request)
				if err != errInjectedWrite || !got.Cleared || got.Reusable || got.Commit.Log.AcknowledgedRecords != recordIndex || got.Commit.Log.LastLSN != uint64(recordIndex+1) || !got.Commit.Log.LastAppend.Attempted || got.Commit.Log.LastAppend.Page != int64(recordIndex) || got.Commit.Log.LastAppend.WrittenBlocks != int64(failedBlock-1) || got.Commit.Log.LastAppend.Acknowledged {
					t.Fatalf("record=%d failedBlock=%d receipt/error=(%+v,%v)", recordIndex+1, failedBlock, got.Commit.Log, err)
				}
				restarted := f.restart(t)
				if _, err := reopen(t, f, restarted); err != nil {
					t.Fatal(err)
				}
				if readOwner(t, restarted, f.data).Phase != storagepagelifecycle.Retired || !bytes.Equal(readPage(t, restarted, f.data, pageID), make([]byte, int(dataPageBytes))) {
					t.Fatal("uncommitted record prefix did not recover to cleared page plus retired ownership")
				}
			})
		}
	}
}

func TestReuseWALAndOwnershipBarrierCutsRetainRecoveryReceipts(t *testing.T) {
	for flushOrdinal := 1; flushOrdinal <= 4; flushOrdinal++ {
		t.Run([]string{"unused", "begin", "image", "commit", "ownership"}[flushOrdinal], func(t *testing.T) {
			f := makeFixture(t)
			device := f.device(map[int]hddwritebackcache.BarrierCut{flushOrdinal: {Kind: hddwritebackcache.AfterAllMedia}})
			got, err := Reuse(device, f.log, f.data, f.checkpoint, f.request)
			if err != errCutAck || !got.Cleared || got.Reusable || got.PageID != 0 || got.Ownership != (storagepagelifecycle.State{}) {
				t.Fatalf("result/error=(%+v,%v)", got, err)
			}
			if flushOrdinal < 4 {
				if got.Commit.Log.AcknowledgedRecords != flushOrdinal-1 || got.Commit.Log.LastAppend.Acknowledged {
					t.Fatalf("WAL receipt=%+v", got.Commit.Log)
				}
			} else if got.Commit.Log.AcknowledgedRecords != 3 || !got.Commit.Data.Interrupted {
				t.Fatalf("ownership replay receipt=%+v", got.Commit)
			}
			restarted := f.restart(t)
			_, reopenErr := reopen(t, f, restarted)
			if reopenErr != nil {
				t.Fatalf("complete durable prefix should reopen: %v", reopenErr)
			}
			state := readOwner(t, restarted, f.data)
			if flushOrdinal < 3 && state.Phase != storagepagelifecycle.Retired {
				t.Fatalf("owner became reusable without committed WAL: %+v", state)
			}
			if flushOrdinal >= 3 && state != (storagepagelifecycle.State{Phase: storagepagelifecycle.Reusable, Generation: 7}) {
				t.Fatalf("durable committed owner was not recovered: %+v", state)
			}
			if !bytes.Equal(readPage(t, restarted, f.data, pageID), make([]byte, int(dataPageBytes))) {
				t.Fatal("clear barrier was acknowledged before publication cut")
			}
		})
	}
}

func TestReuseDamagedInterruptedWALReopenRefusesWithoutDataReplay(t *testing.T) {
	f := makeFixture(t)
	device := f.device(map[int]hddwritebackcache.BarrierCut{1: {
		Kind: hddwritebackcache.AtSector, SectorIndex: 0,
		MediaCut: hddwritecrashcuts.Cut{Kind: hddwritecrashcuts.DuringMediaWrite, WrittenPrefix: intPointer(1)},
	}})
	got, err := Reuse(device, f.log, f.data, f.checkpoint, f.request)
	if err != errCutAck || !got.Cleared || got.Reusable || got.Commit.Log.AcknowledgedRecords != 0 {
		t.Fatalf("result/error=(%+v,%v)", got, err)
	}
	restarted := f.restart(t)
	if _, err := reopen(t, f, restarted); err == nil {
		t.Fatal("damaged WAL tail unexpectedly reopened")
	}
	if readOwner(t, restarted, f.data).Phase != storagepagelifecycle.Retired {
		t.Fatal("damaged WAL tail changed durable ownership")
	}
}

func TestReuseBlockWriteRefusalDuringWALRetainsCommittedClearReceipt(t *testing.T) {
	f := makeFixture(t)
	device := f.device(nil)
	device.failWriteAt = int(dataPageBytes/blockBytes) + 2
	got, err := Reuse(device, f.log, f.data, f.checkpoint, f.request)
	if err != errInjectedWrite || !got.Cleared || got.Reusable || got.Commit.Log.AcknowledgedRecords != 0 || !got.Commit.Log.LastAppend.Attempted || got.Commit.Log.LastAppend.WrittenBlocks != 1 {
		t.Fatalf("result/error=(%+v,%v)", got, err)
	}
	restarted := f.restart(t)
	if _, err := reopen(t, f, restarted); err != nil {
		t.Fatal(err)
	}
	if readOwner(t, restarted, f.data).Phase != storagepagelifecycle.Retired || !bytes.Equal(readPage(t, restarted, f.data, pageID), make([]byte, int(dataPageBytes))) {
		t.Fatal("partial WAL append lost the acknowledged clear or retired ownership")
	}
}

func TestReuseShortReadBeforePreflightHasNoEffects(t *testing.T) {
	f := makeFixture(t)
	for _, short := range []bool{false, true} {
		device := f.device(nil)
		if short {
			device.shortReadAt = 1
		} else {
			device.failReadAt = 1
		}
		got, err := Reuse(device, f.log, f.data, f.checkpoint, f.request)
		want := errInjectedRead
		if short {
			want = storagepageio.ErrBlockWidthMismatch
		}
		if err != want || !reflect.DeepEqual(got, Result{}) || device.writes != 0 || device.flushes != 0 {
			t.Fatalf("short=%v result/error=(%+v,%v) writes/flushes=%d/%d", short, got, err, device.writes, device.flushes)
		}
	}
}

func TestReuseAppendReadRefusalPreservesAcknowledgedClear(t *testing.T) {
	probe := makeFixture(t)
	probeDevice := probe.device(nil)
	if _, err := Reuse(probeDevice, probe.log, probe.data, probe.checkpoint, probe.request); err != nil {
		t.Fatal(err)
	}
	if probeDevice.readAtFirstWrite == 0 {
		t.Fatal("successful preparation did not identify its read-only prefix")
	}
	for _, short := range []bool{false, true} {
		f := makeFixture(t)
		device := f.device(nil)
		if short {
			device.shortReadAt = probeDevice.readAtFirstWrite + 1
		} else {
			device.failReadAt = probeDevice.readAtFirstWrite + 1
		}
		got, err := Reuse(device, f.log, f.data, f.checkpoint, f.request)
		want := errInjectedRead
		if short {
			want = storagepageio.ErrBlockWidthMismatch
		}
		if err != want || got.Checkpoint.Epoch != 5 || !got.ClearAttempted || got.WrittenBlocks != dataPageBytes/blockBytes || !got.Cleared || got.Commit.Log.AcknowledgedRecords != 0 || got.Reusable {
			t.Fatalf("short=%v result/error=(%+v,%v)", short, got, err)
		}
		restarted := f.restart(t)
		if _, err := reopen(t, f, restarted); err != nil {
			t.Fatal(err)
		}
		if readOwner(t, restarted, f.data).Phase != storagepagelifecycle.Retired || !bytes.Equal(readPage(t, restarted, f.data, pageID), make([]byte, int(dataPageBytes))) {
			t.Fatal("post-clear WAL read refusal did not retain the acknowledged zero page and retired owner")
		}
	}
}

func FuzzReuseInvalidEpochRefusesBeforeDevice(f *testing.F) {
	f.Add(uint64(0))
	f.Add(uint64(9_007_199_254_740_992))
	f.Add(^uint64(0))
	f.Fuzz(func(t *testing.T, epoch uint64) {
		if epoch != 0 && epoch <= 9_007_199_254_740_991 {
			t.Skip()
		}
		got, err := Reuse(nil, storagepagelayout.Layout{}, storagepagelayout.Layout{}, storagepagelayout.Layout{}, storagebpluspagereuseplan.Request{Epoch: epoch})
		if err != storagewalreadycommit.ErrInvalidEpoch || !reflect.DeepEqual(got, Result{}) {
			t.Fatalf("epoch=%d result/error=(%+v,%v)", epoch, got, err)
		}
	})
}

func intPointer(value int) *int { return &value }
