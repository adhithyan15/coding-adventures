package storagebplusownedretirementcommit

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusownedretirementplan "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-owned-retirement-plan"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagepageownershipcell "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-cell"
	storagepageownershipplacement "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-placement"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
	storagewalredoapply "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-redo-apply"
)

const (
	blockBytes   int64 = 8
	pageBytes    int64 = 128
	logPageBytes int64 = 256
	retiredPage  int64 = 3
	cellPage     int64 = 19
)

var errInjected = errors.New("injected device error")

type faultDevice struct {
	base                   blockdevicecontract.Device
	reads, writes, flushes int
	failWrite, failFlush   int
}

func (d *faultDevice) Geometry() blockdevicecontract.Geometry { return d.base.Geometry() }
func (d *faultDevice) ReadBlock(id int64) ([]byte, error)     { d.reads++; return d.base.ReadBlock(id) }
func (d *faultDevice) WriteBlock(id int64, data []byte) error {
	d.writes++
	if d.failWrite > 0 && d.writes == d.failWrite {
		return errInjected
	}
	return d.base.WriteBlock(id, data)
}
func (d *faultDevice) Flush() error {
	d.flushes++
	if d.failFlush > 0 && d.flushes == d.failFlush {
		return errInjected
	}
	return d.base.Flush()
}

type fixture struct {
	base                  *memoryblockdevice.Memory
	log, data, checkpoint storagepagelayout.Layout
	request               storagebplusownedretirementplan.Request
}

func newFixture(t *testing.T, slots int64) fixture {
	t.Helper()
	geometry := blockdevicecontract.Geometry{BlockCount: 2048, BytesPerBlock: blockBytes}
	base, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	log := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: slots, BlocksPerPage: logPageBytes / blockBytes}
	data := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 256, PageCount: 32, BlocksPerPage: pageBytes / blockBytes}
	checkpoint := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 768, PageCount: 2, BlocksPerPage: 5}
	catalog, err := storagebplusrootpage.Encode(pageBytes, 1)
	if err != nil {
		t.Fatal(err)
	}
	parent, err := storagebplusinternalpage.Encode(pageBytes, storagebplusinternalpage.Internal{LeftPage: 2, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: retiredPage}}})
	if err != nil {
		t.Fatal(err)
	}
	left, err := storagebplusleafpage.Encode(pageBytes, storagebplusleafpage.Leaf{NextPage: retiredPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("b"), Value: []byte("left")}}})
	if err != nil {
		t.Fatal(err)
	}
	right, err := storagebplusleafpage.Encode(pageBytes, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	owner, err := storagepageownershipcell.EncodePage(pageBytes, retiredPage, storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 2})
	if err != nil {
		t.Fatal(err)
	}
	pager, err := storagepageio.Open(base, data)
	if err != nil {
		t.Fatal(err)
	}
	for id, image := range map[int64][]byte{0: catalog, 1: parent, 2: left, retiredPage: right, cellPage: owner} {
		if _, err := pager.WritePage(id, image); err != nil {
			t.Fatal(err)
		}
	}
	frame, err := storagewalcheckpointslot.Stage(storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1})
	if err != nil {
		t.Fatal(err)
	}
	frame[storagewalcheckpointslot.GuardOffset] = 0
	checkpointPage := make([]byte, 40)
	copy(checkpointPage, frame)
	cpPager, err := storagepageio.Open(base, checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	if _, err := cpPager.WritePage(0, checkpointPage); err != nil {
		t.Fatal(err)
	}
	if err := base.Flush(); err != nil {
		t.Fatal(err)
	}
	return fixture{base: base, log: log, data: data, checkpoint: checkpoint, request: storagebplusownedretirementplan.Request{Epoch: 1, TxID: 77, CatalogID: 0, Key: []byte("z"), Managed: storagepageownershipplacement.PageRange{First: 0, Count: 8}, Cells: storagepageownershipplacement.PageRange{First: 16, Count: 8}, ExpectedGeneration: 2}}
}

func (f fixture) run(t *testing.T, failWrite, failFlush int) (Result, *faultDevice, error) {
	t.Helper()
	device := &faultDevice{base: f.base, failWrite: failWrite, failFlush: failFlush}
	got, err := Retire(device, f.log, f.data, f.checkpoint, f.request)
	return got, device, err
}

func TestRetirePublishesAllFiveRecordsBeforeThreeDataImages(t *testing.T) {
	f := newFixture(t, 8)
	got, device, err := f.run(t, 0, 0)
	if err != nil {
		t.Fatal(err)
	}
	if !got.Retired || got.RetiredPage != retiredPage || got.Ownership != (storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 2, Epoch: 1, CommitLSN: 5}) {
		t.Fatalf("success=%+v", got)
	}
	if got.Checkpoint != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1}) || got.Commit.Log.AcknowledgedRecords != 5 || got.Commit.Log.LastLSN != 5 || !got.Commit.Log.LastAppend.Acknowledged || len(got.Commit.Log.Committed) != 5 {
		t.Fatalf("log receipt=%+v", got.Commit.Log)
	}
	if got.Commit.Data.AcknowledgedWrites != 3 || got.Commit.Data.Interrupted {
		t.Fatalf("data receipt=%+v", got.Commit.Data)
	}
	if device.writes != 5*int(logPageBytes/blockBytes)+3*int(pageBytes/blockBytes) || device.flushes != 8 {
		t.Fatalf("effects=%d writes/%d flushes", device.writes, device.flushes)
	}
	for _, id := range []int64{2, 1, cellPage} {
		found := false
		for _, record := range got.Commit.Log.Committed {
			if record.Kind == storagewalrecord.WritePageImage && record.PageID == id {
				found = true
			}
		}
		if !found {
			t.Fatalf("missing persisted page image %d", id)
		}
	}
}

func TestRetireUsesCommitRankAfterExistingClosedWALPrefix(t *testing.T) {
	f := newFixture(t, 8)
	prior := []storagewalrecord.Record{
		{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 55},
		{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 55, PageID: 9, Image: bytes.Repeat([]byte{0x31}, int(pageBytes))},
		{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 55},
	}
	pager, err := storagepageio.Open(f.base, f.log)
	if err != nil {
		t.Fatal(err)
	}
	for i, record := range prior {
		page, encodeErr := storagewalpageslot.EncodePage(logPageBytes, record)
		if encodeErr != nil {
			t.Fatal(encodeErr)
		}
		if _, err := pager.WritePage(int64(i), page); err != nil {
			t.Fatal(err)
		}
	}
	if err := f.base.Flush(); err != nil {
		t.Fatal(err)
	}
	got, _, err := f.run(t, 0, 0)
	if err != nil {
		t.Fatal(err)
	}
	if !got.Retired || got.Commit.Log.AcknowledgedRecords != 5 || got.Commit.Log.LastLSN != 8 || got.Ownership.CommitLSN != 8 {
		t.Fatalf("existing WAL prefix rank=%+v", got)
	}
}

func TestRetireHandlesSecondRightLeafPosition(t *testing.T) {
	f := newFixture(t, 8)
	parent, err := storagebplusinternalpage.Encode(pageBytes, storagebplusinternalpage.Internal{LeftPage: 2, Separators: []storagebplusinternalpage.Separator{{Key: []byte("m"), RightPage: 3}, {Key: []byte("t"), RightPage: 4}}})
	if err != nil {
		t.Fatal(err)
	}
	left, err := storagebplusleafpage.Encode(pageBytes, storagebplusleafpage.Leaf{NextPage: 3, Entries: []storagebplusleafpage.Entry{{Key: []byte("b"), Value: []byte("left")}}})
	if err != nil {
		t.Fatal(err)
	}
	middle, err := storagebplusleafpage.Encode(pageBytes, storagebplusleafpage.Leaf{NextPage: 4, Entries: []storagebplusleafpage.Entry{{Key: []byte("n"), Value: []byte("middle")}}})
	if err != nil {
		t.Fatal(err)
	}
	right, err := storagebplusleafpage.Encode(pageBytes, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage})
	if err != nil {
		t.Fatal(err)
	}
	owner, err := storagepageownershipcell.EncodePage(pageBytes, 4, storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 2})
	if err != nil {
		t.Fatal(err)
	}
	pager, err := storagepageio.Open(f.base, f.data)
	if err != nil {
		t.Fatal(err)
	}
	for id, image := range map[int64][]byte{1: parent, 2: left, 3: middle, 4: right, 20: owner} {
		if _, err := pager.WritePage(id, image); err != nil {
			t.Fatal(err)
		}
	}
	if err := f.base.Flush(); err != nil {
		t.Fatal(err)
	}
	f.request.Key = []byte("z")
	got, _, err := f.run(t, 0, 0)
	if err != nil {
		t.Fatal(err)
	}
	wantState := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 2, Epoch: 1, CommitLSN: 5}
	if !got.Retired || got.RetiredPage != 4 || got.Ownership != wantState || got.Commit.Log.Committed[3].PageID != 20 {
		t.Fatalf("second-position retirement=%+v", got)
	}
	decoded, err := storagepageownershipcell.DecodePage(got.Commit.Log.Committed[3].Image, 4)
	if err != nil || decoded != wantState {
		t.Fatalf("second-position cell=(%+v,%v)", decoded, err)
	}
}

func TestRetirePreservesAppendPrefixAndWithholdsSuccessOnLogFailure(t *testing.T) {
	f := newFixture(t, 8)
	// Each 256-byte WAL page writes 32 blocks; fail during the second record.
	got, device, err := f.run(t, 33, 0)
	if err != errInjected || got.Retired || got.RetiredPage != 0 || got.Ownership != (storagepagelifecycle.State{}) {
		t.Fatalf("log failure=(%+v,%v)", got, err)
	}
	if got.Commit.Log.AcknowledgedRecords != 1 || got.Commit.Log.LastLSN != 2 || !got.Commit.Log.LastAppend.Attempted || got.Commit.Log.LastAppend.Acknowledged || got.Commit.Log.Committed != nil {
		t.Fatalf("partial log receipt=%+v", got.Commit.Log)
	}
	if got.Commit.Data != (storagewalredoapply.Receipt{}) || device.flushes != 1 || device.writes != 33 {
		t.Fatalf("data began before full commit: receipt=%+v flushes=%d", got.Commit.Data, device.flushes)
	}
}

func TestRetirePreservesCommitWhenDataReplayFails(t *testing.T) {
	f := newFixture(t, 8)
	// Five WAL pages (160 writes) all acknowledge; fail the first data block.
	got, device, err := f.run(t, 161, 0)
	if err != errInjected || got.Retired || got.RetiredPage != 0 || got.Ownership != (storagepagelifecycle.State{}) {
		t.Fatalf("data failure=(%+v,%v)", got, err)
	}
	if got.Commit.Log.AcknowledgedRecords != 5 || got.Commit.Log.LastLSN != 5 || len(got.Commit.Log.Committed) != 5 {
		t.Fatalf("committed WAL receipt lost: %+v", got.Commit.Log)
	}
	if !got.Commit.Data.Interrupted || got.Commit.Data.AcknowledgedWrites != 0 || got.Commit.Data.PageID != 2 || got.Commit.Data.RecordLSN != 2 || device.writes != 161 {
		t.Fatalf("data partial receipt=%+v writes=%d", got.Commit.Data, device.writes)
	}
}

func TestRetirePreflightFailureDoesNotWriteOrFlush(t *testing.T) {
	f := newFixture(t, 8)
	f.request.ExpectedGeneration = 1
	got, device, err := f.run(t, 0, 0)
	if err != storagepagelifecycle.ErrGeneration || !reflect.DeepEqual(got, Result{}) {
		t.Fatalf("preflight=(%+v,%v)", got, err)
	}
	if device.writes != 0 || device.flushes != 0 {
		t.Fatalf("preflight effects=%d/%d", device.writes, device.flushes)
	}
}

func TestRetireStopsOnWALBarrierFailureBeforeDataReplay(t *testing.T) {
	f := newFixture(t, 8)
	got, device, err := f.run(t, 0, 3)
	if err != errInjected || got.Retired || got.Commit.Log.AcknowledgedRecords != 2 || got.Commit.Log.LastLSN != 3 || got.Commit.Log.LastAppend.Acknowledged || got.Commit.Log.Committed != nil {
		t.Fatalf("barrier failure=(%+v,%v)", got, err)
	}
	if got.Commit.Data != (storagewalredoapply.Receipt{}) || device.writes != 3*int(logPageBytes/blockBytes) || device.flushes != 3 {
		t.Fatalf("barrier failure replayed data: %+v writes=%d flushes=%d", got.Commit.Data, device.writes, device.flushes)
	}
}

func FuzzRetireOwnedPage(f *testing.F) {
	for _, seed := range [][]byte{{}, {1}, {1, 2, 3}, {0xff, 0, 1, 2}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 16 {
			t.Skip()
		}
		fixture := newFixture(t, 8)
		if len(raw) > 0 {
			fixture.request.ExpectedGeneration = uint64(raw[0]%4) + 1
		}
		if len(raw) > 1 {
			fixture.request.Epoch = uint64(raw[1]%2) + 1
		}
		if len(raw) > 2 {
			fixture.request.TxID = uint64(raw[2]) + 1
		}
		got, device, err := fixture.run(t, 0, 0)
		if err != nil && got.Commit.Log.AcknowledgedRecords == 0 && (device.writes != 0 || device.flushes != 0) {
			t.Fatalf("preflight refusal had effects: %+v %v writes=%d flushes=%d", got, err, device.writes, device.flushes)
		}
		if err == nil {
			if !got.Retired || got.RetiredPage != retiredPage || len(got.Commit.Log.Committed) != 5 || got.Commit.Data.AcknowledgedWrites != 3 {
				t.Fatalf("bad success %+v", got)
			}
		}
		if err != nil && (got.Retired || got.RetiredPage != 0 || got.Ownership != (storagepagelifecycle.State{})) {
			t.Fatalf("failure exposed success fields %+v %v", got, err)
		}
	})
}
