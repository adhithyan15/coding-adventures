package storagebpluspagereuseplan

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagepageownershipcell "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-cell"
	storagepageownershipplacement "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-placement"
	storagepagereuseboundary "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-reuse-boundary"
	storagewalappend "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-append"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
)

const (
	blockBytes    int64 = 8
	dataPageBytes int64 = 64
	walPageBytes  int64 = 256
	pageID        int64 = 8
	cellID        int64 = 16
)

var errRead = errors.New("injected block read failure")

type tracedDevice struct {
	inner      blockdevicecontract.Device
	reads      []int64
	writes     int
	flushes    int
	failReadAt int
}

func (d *tracedDevice) Geometry() blockdevicecontract.Geometry { return d.inner.Geometry() }
func (d *tracedDevice) ReadBlock(id int64) ([]byte, error) {
	d.reads = append(d.reads, id)
	if d.failReadAt > 0 && len(d.reads) == d.failReadAt {
		return nil, errRead
	}
	return d.inner.ReadBlock(id)
}
func (d *tracedDevice) WriteBlock(id int64, data []byte) error {
	d.writes++
	return d.inner.WriteBlock(id, data)
}
func (d *tracedDevice) Flush() error { d.flushes++; return d.inner.Flush() }

type fixture struct {
	device     blockdevicecontract.Device
	log        storagepagelayout.Layout
	data       storagepagelayout.Layout
	checkpoint storagepagelayout.Layout
	request    Request
}

func makeFixture(t testing.TB, logPages int64, records []storagewalrecord.Record, treePage int64) fixture {
	t.Helper()
	geometry := blockdevicecontract.Geometry{BlockCount: 512, BytesPerBlock: blockBytes}
	device, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	log := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: logPages, BlocksPerPage: walPageBytes / blockBytes}
	data := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 192, PageCount: 24, BlocksPerPage: dataPageBytes / blockBytes}
	checkpoint := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 400, PageCount: 2, BlocksPerPage: 5}
	dataPager, err := storagepageio.Open(device, data)
	if err != nil {
		t.Fatal(err)
	}
	catalog, err := storagebplusrootpage.Encode(dataPageBytes, treePage)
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
	if _, err := dataPager.WritePage(treePage, leaf); err != nil {
		t.Fatal(err)
	}
	state := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 7, Epoch: 4, CommitLSN: 3}
	ownerPage, err := storagepageownershipcell.EncodePage(dataPageBytes, pageID, state)
	if err != nil {
		t.Fatal(err)
	}
	if treePage != cellID {
		if _, err := dataPager.WritePage(cellID, ownerPage); err != nil {
			t.Fatal(err)
		}
	}
	checkpointPager, err := storagepageio.Open(device, checkpoint)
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
	if _, err := checkpointPager.WritePage(0, cpPage); err != nil {
		t.Fatal(err)
	}
	walPager, err := storagepageio.Open(device, log)
	if err != nil {
		t.Fatal(err)
	}
	for index, record := range records {
		page, encodeErr := storagewalpageslot.EncodePage(walPageBytes, record)
		if encodeErr != nil {
			t.Fatal(encodeErr)
		}
		if _, err := walPager.WritePage(int64(index), page); err != nil {
			t.Fatal(err)
		}
	}
	if err := device.Flush(); err != nil {
		t.Fatal(err)
	}
	return fixture{device: device, log: log, data: data, checkpoint: checkpoint, request: Request{
		Epoch: 5, TxID: 77, CatalogID: 0, PageID: pageID,
		Managed: storagepageownershipplacement.PageRange{First: 8, Count: 4},
		Cells:   storagepageownershipplacement.PageRange{First: 16, Count: 4}, ExpectedGeneration: 7,
	}}
}

func (f fixture) run(t testing.TB, failReadAt int) (Plan, *tracedDevice, error) {
	t.Helper()
	device := &tracedDevice{inner: f.device, failReadAt: failReadAt}
	plan, err := Prepare(device, f.log, f.data, f.checkpoint, f.request)
	return plan, device, err
}

func imageRecord(kind storagewalrecord.Kind, lsn, txID uint64, id int64) storagewalrecord.Record {
	return storagewalrecord.Record{Kind: kind, LSN: lsn, TxID: txID, PageID: id, Image: []byte{0x51, 0x52}}
}

func TestPrepareReturnsExactDetachedOneCellTransaction(t *testing.T) {
	f := makeFixture(t, 6, nil, 1)
	plan, trace, err := f.run(t, 0)
	if err != nil {
		t.Fatal(err)
	}
	wantState, err := storagepagereuseboundary.Prepare(
		storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 7, Epoch: 4, CommitLSN: 3}, 7, plan.Checkpoint,
	)
	if err != nil {
		t.Fatal(err)
	}
	if plan.PageID != pageID || plan.CellID != cellID || plan.Checkpoint != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 5, PreviousLSN: 3}) || plan.Ownership != wantState {
		t.Fatalf("plan metadata=%+v", plan)
	}
	if len(plan.Records) != 3 || plan.Records[0].Kind != storagewalrecord.BeginTransaction || plan.Records[0].LSN != 1 || plan.Records[0].TxID != 77 || plan.Records[2].Kind != storagewalrecord.CommitTransaction || plan.Records[2].LSN != 3 || plan.Records[2].TxID != 77 {
		t.Fatalf("transaction shape=%+v", plan.Records)
	}
	wantImage, err := storagepageownershipcell.EncodePage(dataPageBytes, pageID, wantState)
	if err != nil {
		t.Fatal(err)
	}
	if plan.Records[1].Kind != storagewalrecord.WritePageImage || plan.Records[1].LSN != 2 || plan.Records[1].TxID != 77 || plan.Records[1].PageID != cellID || !bytes.Equal(plan.Records[1].Image, wantImage) {
		t.Fatalf("ownership image record=%+v", plan.Records[1])
	}
	if trace.writes != 0 || trace.flushes != 0 {
		t.Fatalf("planner wrote/flushed %d/%d", trace.writes, trace.flushes)
	}
	page, err := storagepageio.Open(f.device, f.data)
	if err != nil {
		t.Fatal(err)
	}
	stored, err := page.ReadPage(cellID)
	if err != nil {
		t.Fatal(err)
	}
	oldState, err := storagepageownershipcell.DecodePage(stored, pageID)
	if err != nil || oldState.Phase != storagepagelifecycle.Retired || oldState.Generation != 7 {
		t.Fatalf("device changed: %+v %v", oldState, err)
	}
	plan.Records[1].Image[0] ^= 0xff
	again, _, err := f.run(t, 0)
	if err != nil || !bytes.Equal(again.Records[1].Image, wantImage) {
		t.Fatalf("receipt image aliases caller: err=%v", err)
	}
}

func TestPrepareRejectsEveryWALImageReferenceIncludingOpenTransaction(t *testing.T) {
	for _, target := range []int64{pageID, cellID} {
		for _, committed := range []bool{false, true} {
			name := "unfinished"
			if committed {
				name = "committed"
			}
			t.Run(name+"-target", func(t *testing.T) {
				records := []storagewalrecord.Record{
					{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 10},
					imageRecord(storagewalrecord.WritePageImage, 2, 10, target),
				}
				if committed {
					records = append(records, storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 10})
				}
				f := makeFixture(t, 6, records, 1)
				got, _, err := f.run(t, 0)
				if err != ErrWALReference || !reflect.DeepEqual(got, Plan{}) {
					t.Fatalf("plan/error=(%+v,%v), want zero/ErrWALReference", got, err)
				}
			})
		}
	}
}

func TestPrepareChecksPageThenCellAndCapacityBeforePlacement(t *testing.T) {
	for _, tc := range []struct {
		name string
		tree int64
		want error
	}{
		{name: "page", tree: pageID, want: ErrProtectedPage},
		{name: "cell", tree: cellID, want: ErrProtectedCell},
	} {
		t.Run(tc.name, func(t *testing.T) {
			f := makeFixture(t, 6, nil, tc.tree)
			got, _, err := f.run(t, 0)
			if err != tc.want || !reflect.DeepEqual(got, Plan{}) {
				t.Fatalf("plan/error=(%+v,%v), want zero/%v", got, err, tc.want)
			}
		})
	}
	f := makeFixture(t, 4, []storagewalrecord.Record{{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 9}, imageRecord(storagewalrecord.WritePageImage, 2, 9, 2)}, 1)
	f.request.PageID = -1
	got, _, err := f.run(t, 0)
	if err != storagewalpreparecommit.ErrInsufficientSlots || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("capacity precedence=(%+v,%v)", got, err)
	}
}

func TestPreparePreservesReuseAndReadyEpochRefusals(t *testing.T) {
	f := makeFixture(t, 6, nil, 1)
	f.request.ExpectedGeneration++
	got, _, err := f.run(t, 0)
	if err != storagepagelifecycle.ErrGeneration || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("generation=(%+v,%v)", got, err)
	}
	f = makeFixture(t, 6, nil, 1)
	f.request.Epoch++
	got, _, err = f.run(t, 0)
	if err != storagewalreadycommit.ErrCheckpointEpoch || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("epoch=(%+v,%v)", got, err)
	}
	f = makeFixture(t, 6, nil, 1)
	cpPager, err := storagepageio.Open(f.device, f.checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	frame, err := storagewalcheckpointslot.Stage(storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 5, PreviousLSN: 2})
	if err != nil {
		t.Fatal(err)
	}
	frame[storagewalcheckpointslot.GuardOffset] = 0
	cpPage := make([]byte, int(f.checkpoint.BlocksPerPage*blockBytes))
	copy(cpPage, frame)
	if _, err := cpPager.WritePage(0, cpPage); err != nil {
		t.Fatal(err)
	}
	if err := f.device.Flush(); err != nil {
		t.Fatal(err)
	}
	got, _, err = f.run(t, 0)
	if err != storagepagereuseboundary.ErrRetirementRank || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("retirement rank=(%+v,%v)", got, err)
	}
}

func TestPreparePreservesOwnershipDecodeAndTransactionErrors(t *testing.T) {
	f := makeFixture(t, 6, nil, 1)
	pager, err := storagepageio.Open(f.device, f.data)
	if err != nil {
		t.Fatal(err)
	}
	wrongOwner, err := storagepageownershipcell.EncodePage(dataPageBytes, pageID+1, storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 7, Epoch: 4, CommitLSN: 3})
	if err != nil {
		t.Fatal(err)
	}
	if _, err := pager.WritePage(cellID, wrongOwner); err != nil {
		t.Fatal(err)
	}
	if err := f.device.Flush(); err != nil {
		t.Fatal(err)
	}
	got, _, err := f.run(t, 0)
	if err != storagepageownershipcell.ErrCellPageID || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("ownership decode=(%+v,%v)", got, err)
	}
	f = makeFixture(t, 6, nil, 1)
	f.request.TxID = 0
	got, _, err = f.run(t, 0)
	if err != storagewalrecord.ErrTxID || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("transaction validation=(%+v,%v)", got, err)
	}
}

func TestPrepareForwardsEveryFirstReadFaultWithoutEffects(t *testing.T) {
	f := makeFixture(t, 6, nil, 1)
	_, baseline, err := f.run(t, 0)
	if err != nil {
		t.Fatal(err)
	}
	if len(baseline.reads) == 0 {
		t.Fatal("successful path made no reads")
	}
	for failAt := 1; failAt <= len(baseline.reads); failAt++ {
		got, trace, err := f.run(t, failAt)
		if err != errRead || !reflect.DeepEqual(got, Plan{}) {
			t.Fatalf("read %d: plan/error=(%+v,%v)", failAt, got, err)
		}
		if trace.writes != 0 || trace.flushes != 0 {
			t.Fatalf("read %d wrote/flushed", failAt)
		}
	}
}

func TestPrepareSurfacesDamagedWALTailBeforeTreeOrCell(t *testing.T) {
	f := makeFixture(t, 6, nil, 1)
	walPager, err := storagepageio.Open(f.device, f.log)
	if err != nil {
		t.Fatal(err)
	}
	damaged := make([]byte, int(walPageBytes))
	damaged[0] = 0x7f
	if _, err := walPager.WritePage(0, damaged); err != nil {
		t.Fatal(err)
	}
	if err := f.device.Flush(); err != nil {
		t.Fatal(err)
	}
	got, _, err := f.run(t, 0)
	var damagedTail *storagewalappend.DamagedTailError
	if !errors.As(err, &damagedTail) || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("damaged tail=(%+v,%v)", got, err)
	}
}

func FuzzWALReferenceClassifier(f *testing.F) {
	f.Add([]byte{byte(storagewalrecord.WritePageImage), 8, byte(storagewalrecord.BeginTransaction), 16}, int64(8), int64(16))
	f.Add([]byte{byte(storagewalrecord.CommitTransaction), 3}, int64(8), int64(16))
	f.Add([]byte{}, int64(-1), int64(0))
	f.Fuzz(func(t *testing.T, kindsAndIDs []byte, pageID, cellID int64) {
		if len(kindsAndIDs) > 2048 {
			t.Skip()
		}
		records := make([]storagewalrecord.Record, 0, len(kindsAndIDs)/2)
		for index := 0; index+1 < len(kindsAndIDs); index += 2 {
			records = append(records, storagewalrecord.Record{Kind: storagewalrecord.Kind(kindsAndIDs[index]), PageID: int64(kindsAndIDs[index+1])})
		}
		want := false
		for _, record := range records {
			if record.Kind == storagewalrecord.WritePageImage && (record.PageID == pageID || record.PageID == cellID) {
				want = true
				break
			}
		}
		if got := walReferencesPage(records, pageID, cellID); got != want {
			t.Fatalf("classifier=%v model=%v records=%+v", got, want, records)
		}
	})
}
