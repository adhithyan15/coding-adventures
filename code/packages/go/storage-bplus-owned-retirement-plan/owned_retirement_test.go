package storagebplusownedretirementplan

import (
	"bytes"
	"errors"
	"reflect"
	"testing"

	blockdevicecontract "github.com/adhithyan15/coding-adventures/code/packages/go/block-device-contract"
	memoryblockdevice "github.com/adhithyan15/coding-adventures/code/packages/go/memory-block-device"
	storagebplusinternalpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-internal-page"
	storagebplusleafpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-leaf-page"
	storagebplusrootpage "github.com/adhithyan15/coding-adventures/code/packages/go/storage-bplus-root-page"
	storagepageio "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-io"
	storagepagelayout "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-layout"
	storagepagelifecycle "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-lifecycle"
	storagepageownershipcell "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-cell"
	storagepageownershipplacement "github.com/adhithyan15/coding-adventures/code/packages/go/storage-page-ownership-placement"
	storagewalcheckpointrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-record"
	storagewalcheckpointslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-checkpoint-slot"
	storagewalpageslot "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-page-slot"
	storagewalpreparecommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-prepare-commit"
	storagewalreadycommit "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-ready-commit"
	storagewalrecord "github.com/adhithyan15/coding-adventures/code/packages/go/storage-wal-record"
)

const (
	blockBytes        int64 = 8
	pageBytes         int64 = 128
	logPageBytes      int64 = 256
	dataBlocksPerPage int64 = pageBytes / blockBytes
	retiredPage       int64 = 3
	cellPage          int64 = 19
)

var errRead = errors.New("injected read failure")

type traceDevice struct {
	base            blockdevicecontract.Device
	reads           []int64
	writes, flushes int
	failAt          int
}

func (d *traceDevice) Geometry() blockdevicecontract.Geometry { return d.base.Geometry() }
func (d *traceDevice) ReadBlock(id int64) ([]byte, error) {
	d.reads = append(d.reads, id)
	if d.failAt > 0 && len(d.reads) == d.failAt {
		return nil, errRead
	}
	return d.base.ReadBlock(id)
}
func (d *traceDevice) WriteBlock(id int64, data []byte) error {
	d.writes++
	return d.base.WriteBlock(id, data)
}
func (d *traceDevice) Flush() error { d.flushes++; return d.base.Flush() }

type fixture struct {
	base                  blockdevicecontract.Device
	log, data, checkpoint storagepagelayout.Layout
	request               Request
}

func newFixture(t *testing.T, logSlots int64, prefix int) fixture {
	t.Helper()
	geometry := blockdevicecontract.Geometry{BlockCount: 2048, BytesPerBlock: blockBytes}
	base, err := memoryblockdevice.New(geometry)
	if err != nil {
		t.Fatal(err)
	}
	log := storagepagelayout.Layout{Geometry: geometry, FirstBlock: 0, PageCount: logSlots, BlocksPerPage: logPageBytes / blockBytes}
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
	pages := map[int64][]byte{0: catalog, 1: parent, 2: left, retiredPage: right, cellPage: owner}
	dataPager, err := storagepageio.Open(base, data)
	if err != nil {
		t.Fatal(err)
	}
	for id, image := range pages {
		if _, err := dataPager.WritePage(id, image); err != nil {
			t.Fatal(err)
		}
	}
	cpFrame, err := storagewalcheckpointslot.Stage(storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1})
	if err != nil {
		t.Fatal(err)
	}
	cpFrame[storagewalcheckpointslot.GuardOffset] = 0
	cpPage := make([]byte, int(checkpoint.BlocksPerPage*blockBytes))
	copy(cpPage, cpFrame)
	cpPager, err := storagepageio.Open(base, checkpoint)
	if err != nil {
		t.Fatal(err)
	}
	if _, err = cpPager.WritePage(0, cpPage); err != nil {
		t.Fatal(err)
	}
	if prefix > 0 {
		prior := []storagewalrecord.Record{{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 100}}
		if prefix >= 3 {
			prior = append(prior,
				storagewalrecord.Record{Kind: storagewalrecord.WritePageImage, LSN: 2, TxID: 100, PageID: 9, Image: bytes.Repeat([]byte{0x5a}, int(pageBytes))},
				storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 3, TxID: 100},
			)
		}
		pager, openErr := storagepageio.Open(base, log)
		if openErr != nil {
			t.Fatal(openErr)
		}
		for i, record := range prior {
			page, encodeErr := storagewalpageslot.EncodePage(logPageBytes, record)
			if encodeErr != nil {
				t.Fatal(encodeErr)
			}
			if _, err = pager.WritePage(int64(i), page); err != nil {
				t.Fatal(err)
			}
		}
	}
	if err := base.Flush(); err != nil {
		t.Fatal(err)
	}
	return fixture{base: base, log: log, data: data, checkpoint: checkpoint, request: Request{Epoch: 1, TxID: 77, CatalogID: 0, Key: []byte("z"), Managed: storagepageownershipplacement.PageRange{First: 0, Count: 8}, Cells: storagepageownershipplacement.PageRange{First: 16, Count: 8}, ExpectedGeneration: 2}}
}

func (f fixture) run(t *testing.T, failAt int) (Plan, *traceDevice, error) {
	t.Helper()
	device := &traceDevice{base: f.base, failAt: failAt}
	got, err := Prepare(device, f.log, f.data, f.checkpoint, f.request)
	return got, device, err
}

func TestPrepareReturnsExactFiveRecordRetirementPlan(t *testing.T) {
	f := newFixture(t, 8, 0)
	got, device, err := f.run(t, 0)
	if err != nil {
		t.Fatal(err)
	}
	wantState := storagepagelifecycle.State{Phase: storagepagelifecycle.Retired, Generation: 2, Epoch: 1, CommitLSN: 5}
	if got.Checkpoint != (storagewalcheckpointrecord.Record{Phase: storagewalcheckpointrecord.Ready, Epoch: 1}) || got.RetiredPage != retiredPage || got.Ownership != wantState || len(got.Records) != 5 {
		t.Fatalf("plan=%+v", got)
	}
	if got.Records[0].Kind != storagewalrecord.BeginTransaction || got.Records[0].LSN != 1 || got.Records[0].TxID != 77 || got.Records[4].Kind != storagewalrecord.CommitTransaction || got.Records[4].LSN != 5 {
		t.Fatalf("transaction boundary=%+v", got.Records)
	}
	wantIDs := []int64{2, 1, cellPage}
	for i, id := range wantIDs {
		record := got.Records[i+1]
		if record.Kind != storagewalrecord.WritePageImage || record.LSN != uint64(i+2) || record.PageID != id || len(record.Image) != int(pageBytes) {
			t.Fatalf("image %d=%+v", i, record)
		}
	}
	decoded, err := storagepageownershipcell.DecodePage(got.Records[3].Image, retiredPage)
	if err != nil || decoded != wantState {
		t.Fatalf("ownership frame=(%+v,%v)", decoded, err)
	}
	if _, err := storagepageownershipcell.DecodePage(got.Records[3].Image, cellPage); err != storagepageownershipcell.ErrCellPageID {
		t.Fatalf("cell identity replaced managed identity: %v", err)
	}
	expectedLeft, err := storagebplusleafpage.Encode(pageBytes, storagebplusleafpage.Leaf{NextPage: storagebplusleafpage.NoNextPage, Entries: []storagebplusleafpage.Entry{{Key: []byte("b"), Value: []byte("left")}}})
	if err != nil {
		t.Fatal(err)
	}
	expectedParent, err := storagebplusinternalpage.Encode(pageBytes, storagebplusinternalpage.Internal{LeftPage: 2})
	if err != nil {
		t.Fatal(err)
	}
	expectedOwner, err := storagepageownershipcell.EncodePage(pageBytes, retiredPage, wantState)
	if err != nil {
		t.Fatal(err)
	}
	wantImages := [][]byte{expectedLeft, expectedParent, expectedOwner}
	for i, image := range wantImages {
		wantRecord := storagewalrecord.Record{Kind: storagewalrecord.WritePageImage, LSN: uint64(i + 2), TxID: 77, PageID: []int64{2, 1, cellPage}[i], Image: image}
		wantFrame, encodeErr := storagewalrecord.Encode(wantRecord)
		if encodeErr != nil {
			t.Fatal(encodeErr)
		}
		gotFrame, encodeErr := storagewalrecord.Encode(got.Records[i+1])
		if encodeErr != nil || !bytes.Equal(gotFrame, wantFrame) {
			t.Fatalf("independent image record %d differs: encode err=%v", i, encodeErr)
		}
	}
	beginFrame, _ := storagewalrecord.Encode(storagewalrecord.Record{Kind: storagewalrecord.BeginTransaction, LSN: 1, TxID: 77})
	commitFrame, _ := storagewalrecord.Encode(storagewalrecord.Record{Kind: storagewalrecord.CommitTransaction, LSN: 5, TxID: 77})
	gotBegin, _ := storagewalrecord.Encode(got.Records[0])
	gotCommit, _ := storagewalrecord.Encode(got.Records[4])
	if !bytes.Equal(gotBegin, beginFrame) || !bytes.Equal(gotCommit, commitFrame) {
		t.Fatal("begin/commit framing or physical rank differs")
	}
	var checkpointAndWAL []int64
	for block := int64(768); block < 778; block++ {
		checkpointAndWAL = append(checkpointAndWAL, block)
	}
	for block := int64(0); block < 256; block++ {
		checkpointAndWAL = append(checkpointAndWAL, block)
	}
	if len(device.reads) < len(checkpointAndWAL) || !reflect.DeepEqual(device.reads[:len(checkpointAndWAL)], checkpointAndWAL) {
		t.Fatalf("checkpoint/log reads were not first and ordered: first reads=%v", device.reads[:min(len(device.reads), len(checkpointAndWAL))])
	}
	if device.writes != 0 || device.flushes != 0 {
		t.Fatalf("planning wrote/flushed %d/%d", device.writes, device.flushes)
	}
	original := bytes.Clone(got.Records[1].Image)
	got.Records[1].Image[0] ^= 0xff
	again, _, err := f.run(t, 0)
	if err != nil || !bytes.Equal(again.Records[1].Image, original) {
		t.Fatal("planned records were not detached")
	}
}

func TestPrepareChecksFiveSlotsBeforeTreeReads(t *testing.T) {
	f := newFixture(t, 5, 1)
	got, device, err := f.run(t, 0)
	if err != storagewalpreparecommit.ErrInsufficientSlots || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("insufficient slots=(%+v,%v)", got, err)
	}
	// Capture reads both checkpoint pages and the complete five-slot log before refusing.
	var expectedReads []int64
	for block := int64(768); block < 778; block++ {
		expectedReads = append(expectedReads, block)
	}
	for block := int64(0); block < 160; block++ {
		expectedReads = append(expectedReads, block)
	}
	if !reflect.DeepEqual(device.reads, expectedReads) || device.writes != 0 || device.flushes != 0 {
		t.Fatalf("read/effect trace=%v/%d/%d", device.reads, device.writes, device.flushes)
	}
	for _, id := range device.reads {
		if id >= f.data.FirstBlock && id < f.data.FirstBlock+f.data.PageCount*f.data.BlocksPerPage {
			t.Fatalf("tree/data was read after slot refusal: %v", device.reads)
		}
	}
}

func TestPrepareRejectsProtectedCatalogOrTreeCellBeforeOwnershipRead(t *testing.T) {
	for _, tc := range []struct {
		name string
		cell int64
	}{
		{"catalog", 0}, {"root", 1},
	} {
		t.Run(tc.name, func(t *testing.T) {
			f := newFixture(t, 8, 0)
			f.request.Cells = storagepageownershipplacement.PageRange{First: tc.cell, Count: 1}
			f.request.Managed = storagepageownershipplacement.PageRange{First: retiredPage, Count: 1}
			got, device, err := f.run(t, 0)
			if err != ErrProtectedCell || !reflect.DeepEqual(got, Plan{}) {
				t.Fatalf("protected-cell=(%+v,%v)", got, err)
			}
			if device.writes != 0 || device.flushes != 0 {
				t.Fatal("protected cell caused effects")
			}
		})
	}
}

func TestPreparePreservesEveryReadFailureWithZeroPlan(t *testing.T) {
	f := newFixture(t, 8, 0)
	_, baseline, err := f.run(t, 0)
	if err != nil {
		t.Fatal(err)
	}
	for read := 1; read <= len(baseline.reads); read++ {
		got, device, err := f.run(t, read)
		if err != errRead || !reflect.DeepEqual(got, Plan{}) {
			t.Fatalf("read %d=(%+v,%v)", read, got, err)
		}
		if device.writes != 0 || device.flushes != 0 {
			t.Fatalf("read failure %d caused effects", read)
		}
	}
}

func TestPrepareRejectsStaleReadyEpochBeforeTreeAndOwnership(t *testing.T) {
	f := newFixture(t, 8, 0)
	f.request.Epoch = 2
	got, device, err := f.run(t, 0)
	if err != storagewalreadycommit.ErrCheckpointEpoch || !reflect.DeepEqual(got, Plan{}) {
		t.Fatalf("stale epoch=(%+v,%v)", got, err)
	}
	if !reflect.DeepEqual(device.reads[:min(len(device.reads), 10)], []int64{768, 769, 770, 771, 772, 773, 774, 775, 776, 777}) || len(device.reads) != 10 {
		t.Fatalf("stale epoch read past checkpoint: %v", device.reads)
	}
	if device.writes != 0 || device.flushes != 0 {
		t.Fatal("stale epoch caused effects")
	}
}

func TestPrepareUsesPhysicalCommitRankAfterExistingClosedPrefix(t *testing.T) {
	f := newFixture(t, 8, 3)
	got, _, err := f.run(t, 0)
	if err != nil {
		t.Fatal(err)
	}
	if len(got.Records) != 5 || got.Records[4].LSN != 8 || got.Ownership.CommitLSN != 8 || got.Records[3].LSN != 7 {
		t.Fatalf("rank did not include existing prefix: state=%+v records=%+v", got.Ownership, got.Records)
	}
}

func TestPreparePreservesStaleAndNonLiveOwnershipRefusals(t *testing.T) {
	for _, tc := range []struct {
		name     string
		state    storagepagelifecycle.State
		expected uint64
		want     error
	}{
		{"stale", storagepagelifecycle.State{Phase: storagepagelifecycle.Live, Generation: 2}, 1, storagepagelifecycle.ErrGeneration},
		{"nonlive", storagepagelifecycle.State{Phase: storagepagelifecycle.Reusable, Generation: 2}, 2, storagepagelifecycle.ErrTransition},
	} {
		t.Run(tc.name, func(t *testing.T) {
			f := newFixture(t, 8, 0)
			image, err := storagepageownershipcell.EncodePage(pageBytes, retiredPage, tc.state)
			if err != nil {
				t.Fatal(err)
			}
			pager, err := storagepageio.Open(f.base, f.data)
			if err != nil {
				t.Fatal(err)
			}
			if _, err = pager.WritePage(cellPage, image); err != nil {
				t.Fatal(err)
			}
			if err = f.base.Flush(); err != nil {
				t.Fatal(err)
			}
			f.request.ExpectedGeneration = tc.expected
			got, device, err := f.run(t, 0)
			if err != tc.want || !reflect.DeepEqual(got, Plan{}) || device.writes != 0 || device.flushes != 0 {
				t.Fatalf("ownership refusal=(%+v,%v)", got, err)
			}
		})
	}
}

func FuzzPrepareOwnedRetirement(f *testing.F) {
	for _, seed := range [][]byte{{}, {1}, {1, 2, 3}, {0xff, 0, 1, 2}} {
		f.Add(seed)
	}
	f.Fuzz(func(t *testing.T, raw []byte) {
		if len(raw) > 32 {
			t.Skip()
		}
		fixture := newFixture(t, 8, 0)
		if len(raw) > 0 {
			fixture.request.ExpectedGeneration = uint64(raw[0]%4) + 1
		}
		if len(raw) > 1 {
			fixture.request.Epoch = uint64(raw[1]%2) + 1
		}
		if len(raw) > 2 {
			fixture.request.TxID = uint64(raw[2]) + 1
		}
		got, device, err := fixture.run(t, 0)
		if device.writes != 0 || device.flushes != 0 {
			t.Fatal("pure planner performed effects")
		}
		if err != nil {
			if !reflect.DeepEqual(got, Plan{}) {
				t.Fatalf("refusal plan=%+v err=%v", got, err)
			}
			return
		}
		if got.RetiredPage != retiredPage || got.Ownership.Phase != storagepagelifecycle.Retired || len(got.Records) != 5 {
			t.Fatalf("plan=%+v input=%x", got, raw)
		}
	})
}
